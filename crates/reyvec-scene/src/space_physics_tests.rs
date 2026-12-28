use super::*;
use reyvec_game::debug_view::DebugKind;
use reyvec_space::ObjectPlace;

fn scene(objects: &str) -> SpaceScene {
    let text = format!(
        r#"(format: "reyvec-space", version: 1,
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [
                (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                {objects}
            ])"#
    );
    SpaceScene::parse(&text).unwrap()
}

fn run(p: &mut SpacePhysics, seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        p.advance(1.0 / 60.0);
    }
}

#[test]
fn turn_survives_the_round_trip() {
    for turn in [[10.0, 20.0, 30.0], [0.0, 90.0, 0.0], [-45.0, 0.0, 170.0]] {
        let back = turn_of(quat(turn));
        let a = quat(turn);
        let b = quat(back);
        assert!(a.dot(b).abs() > 0.9999, "{turn:?} → {back:?}");
        // Тот же поворот, что у формы.
        let m = reyvec_sdf::shape3d::rotation(turn);
        let v = Vec3::new(0.3, -0.7, 0.2);
        assert!((m * v - a * v).length() < 1e-5);
    }
}

#[test]
fn scene_without_bodies_has_no_physics() {
    let s = scene(
        r#"(name: "куб", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (1.0, 1.0, 1.0)))"#,
    );
    assert!(SpacePhysics::new(&s).unwrap().is_none());
}

#[test]
fn box_falls_on_a_table_and_ball_rolls_off_a_slope() {
    let s = scene(
        r#"(name: "стол", material: "м", at: (0.0, 0.5, 0.0), shape: Box(size: (1.0, 0.1, 1.0))),
           (name: "ящик", material: "м", at: (0.0, 2.0, 0.0), turn: (0.0, 30.0, 0.0),
               shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
           (name: "горка", material: "м", at: (3.0, 0.5, 0.0), turn: (0.0, 0.0, 20.0),
               shape: Box(size: (2.0, 0.1, 1.0))),
           (name: "шар", material: "м", at: (3.4, 1.2, 0.0), shape: Sphere(radius: 0.1),
               body: (density: 1000.0, bounce: 0.0))"#,
    );
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    assert_eq!(p.stats().bodies, 2);
    assert_eq!(p.stats().fixed, 3);
    assert_eq!(p.stats().meshes, 0);
    run(&mut p, 3.0);
    let places = p.places();
    let crate_place = places.iter().find(|q| q.object == 2).unwrap();
    // На столе: верх стола 0,55, половина ящика 0,15.
    assert!((crate_place.at[1] - 0.7).abs() < 0.02, "{crate_place:?}");
    assert!(
        (crate_place.turn[1] - 30.0).abs() < 1.0,
        "лёг ровно: {crate_place:?}"
    );
    // Шар скатился по горке влево и лежит на полу.
    let ball = places.iter().find(|q| q.object == 4).unwrap();
    assert!(ball.at[0] < 2.2, "{ball:?}");
    assert!(ball.at[1] < 0.2, "{ball:?}");
    // Кадр рисует их на новых местах; пока тело не улеглось, оно движущееся.
    let mut moving = places.clone();
    for q in &mut moving {
        q.still = false;
    }
    let frame = s.frame_with(3.0, &moving);
    assert!(!frame.still[2] && !frame.still[4] && frame.still[1]);
    let frame = s.frame_with(3.0, &places);
    assert_eq!(frame.shapes[2], s.frame_with(3.0, &moving).shapes[2]);
}

#[test]
fn model_shapes_become_hulls_and_meshes() {
    // Труба — выдавленный круг с дыркой: сложная форма, у тела — оболочка, у
    // неподвижного — сетка.
    let ring = r#"Subtract(base: Cylinder(height: 0.2, radius: 0.3), cut: [Cylinder(height: 0.4, radius: 0.2)])"#;
    let s = scene(&format!(
        r#"(name: "кольцо внизу", material: "м", at: (0.0, 0.1, 0.0), shape: {ring}),
           (name: "кольцо сверху", material: "м", at: (0.0, 1.0, 0.0), shape: {ring}, body: ())"#
    ));
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    assert_eq!(p.stats().meshes, 1);
    run(&mut p, 3.0);
    let top = p.places()[0];
    // Оболочка верхнего кольца — сплошной диск: ложится на нижнее кольцо (верх 0,2).
    assert!((top.at[1] - 0.3).abs() < 0.03, "{top:?}");
    assert_eq!(p.stats().awake, 0, "уснули");
}

#[test]
fn warehouse_rack_splits_into_simple_parts() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenes/3d/warehouse.rspace"
    ))
    .unwrap();
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let rack = &s.objects()[1].shape;
    let parts = pieces(rack).expect("стеллаж раскладывается");
    assert_eq!(parts.len(), 59, "деталей стеллажа");
    // Зеркальные стойки: четыре по углам, на ±0,95 и ±0,27.
    let posts: Vec<Vec3> = parts
        .iter()
        .filter(|(s, _, _)| matches!(s, Shape3D::Cuboid { half } if half[1] > 1.0))
        .map(|p| p.1)
        .collect();
    assert_eq!(posts.len(), 4);
    for p in posts {
        assert!(
            (p.x.abs() - 0.95).abs() < 1e-4 && (p.z.abs() - 0.27).abs() < 1e-4,
            "{p}"
        );
    }
}

/// Ур.11: ель растительности (ствол и конус в масштабе 1,5) — простые части нужного
/// размера, а не сетка: сотня копий строится быстро.
#[test]
fn scaled_tree_splits_into_simple_parts() {
    let tree: reyvec_sdf::Shape3 = ron::from_str(
        "Move(scale: 1.5, shape: Union(shapes: [\
         Move(at: (0.0, 0.8, 0.0), shape: Cylinder(height: 1.6, radius: 0.2)), \
         Paint(material: 1, shape: Move(at: (0.0, 2.6, 0.0), shape: Cone(height: 3.2, bottom: 1.3)))]))",
    )
    .unwrap();
    let parts = pieces(&tree).expect("ель раскладывается");
    assert_eq!(parts.len(), 2);
    let (trunk, at, _) = &parts[0];
    assert!(
        matches!(trunk, Shape3D::Cylinder { half_height, r } if (half_height - 1.2).abs() < 1e-5 && (r - 0.3).abs() < 1e-5),
        "{trunk:?}"
    );
    assert!((at.y - 1.2).abs() < 1e-5, "{at}");
    let (crown, at, _) = &parts[1];
    let Shape3D::Convex(points) = crown else {
        panic!("{crown:?}")
    };
    let widest = points.iter().map(|p| p[0].hypot(p[2])).fold(0.0, f32::max);
    assert!((widest - 1.95).abs() < 1e-4, "{widest}");
    assert!((at.y - 3.9).abs() < 1e-5, "{at}");
}

#[test]
fn crate_lands_on_the_model_rack_shelf() {
    // Стеллаж модели — неподвижный, из простых частей; ящик падает на его верх.
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "стеллаж", material: "м", shape: Use(model: "склад/стеллаж")),
            (name: "ящик", material: "м", at: (0.2, 2.6, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    assert_eq!(p.stats().meshes, 0);
    assert_eq!(p.stats().fixed, 60);
    run(&mut p, 2.0);
    let at = p.places()[0].at;
    // На верхней полке стоят ящики модели: верх 2,29 + 0,17 = 2,46; половина
    // нашего ящика 0,15.
    assert!((at[1] - 2.61).abs() < 0.02, "{at:?}");
}

/// Сцена склада с физикой: на полках стоит, от взрыва падает (проверка 9.15).
#[test]
fn warehouse_crates_stay_on_shelves_until_the_blast() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("warehouse-physics.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    let st = p.stats();
    assert_eq!(st.bodies, 36);
    assert_eq!(st.meshes, 0);
    eprintln!("неподвижных частей: {}", st.fixed);
    let start = p.places();
    run(&mut p, 3.0);
    let rested = p.places();
    for (a, b) in start.iter().zip(&rested) {
        let d = Vec3::from(a.at).distance(Vec3::from(b.at));
        assert!(d < 0.05, "предмет {} уехал на {d}: {a:?} → {b:?}", a.object);
    }
    assert_eq!(p.stats().awake, 0, "всё уснуло на полках");
    // Взрыв перед первым стеллажом на высоте второй полки, как Y в песочнице.
    let hit = p.blast([-1.1, 1.3, -0.4], 2.0, 8.0);
    assert!(hit >= 10, "{hit}");
    run(&mut p, 4.0);
    // Упал: на пол или на полку ниже (на 0,3 м и больше).
    let fallen = p
        .places()
        .iter()
        .zip(&rested)
        .filter(|(now, was)| was.at[1] - now.at[1] > 0.3)
        .count();
    assert!(fallen >= 8, "со стеллажа упало {fallen}");
    eprintln!("упало {fallen}, шаг {:.3} мс", p.stats().step_ms);
}

/// 9.16: улёгшиеся тела кадр считает неподвижными, задетые взрывом — сразу
/// движущимися; засыпают они пачками, и рисованию не приходится пересобирать
/// готовое каждый кадр.
#[test]
fn warehouse_bodies_settle_into_the_still_world_in_batches() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("warehouse-physics.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    let body_objects: Vec<usize> = p.bodies.iter().map(|&(o, _)| o).collect();
    let still_bodies = |p: &SpacePhysics, time: f32| {
        let frame = s.frame_with(time, &p.places());
        body_objects.iter().filter(|&&o| frame.still[o]).count()
    };
    assert_eq!(still_bodies(&p, 0.0), 0, "в начале все движутся");
    run(&mut p, 3.0);
    assert_eq!(p.stats().settled, 36);
    assert_eq!(still_bodies(&p, 3.0), 36, "улеглись — в неподвижном");
    let before = p.stats().changes;
    assert!(before <= 6, "в начале легли за {before} пересборок");
    let hit = p.blast([-1.1, 1.3, -0.4], 2.0, 8.0);
    assert_eq!(still_bodies(&p, 3.0), 36 - hit, "задетые — сразу движутся");
    // Каждый кадр, пока всё летит и укладывается, считаем смены набора неподвижных.
    let mut frames = 0;
    let mut last = Vec::new();
    let mut flips = 0;
    for k in 0..(10 * 60) {
        p.advance(1.0 / 60.0);
        let frame = s.frame_with(3.0 + k as f32 / 60.0, &p.places());
        if frame.still != last {
            flips += 1;
            last = frame.still;
        }
        frames += 1;
    }
    let st = p.stats();
    eprintln!(
        "после взрыва: смен неподвижного {flips} за {frames} кадров, улеглось {} из {}",
        st.settled, st.bodies
    );
    assert!(
        st.awake <= 3,
        "за 10 с почти всё уснуло: не спят {}",
        st.awake
    );
    assert_eq!(st.settled, st.bodies - st.awake);
    // Тело засыпает в одном из мест, раз в полсекунды: смен не больше, чем таких мест
    // за 10 с, плюс пробуждения от толчков. Каждый кадр было бы 600.
    assert!(flips <= 40, "смен неподвижного {flips}");
    // Улёгшееся место не дрожит: те же неподвижные формы — готовое годится (катящиеся
    // ещё мячи — движущиеся).
    let a = s.frame_with(20.0, &p.places());
    p.advance(1.0 / 60.0);
    let b = s.frame_with(20.0, &p.places());
    assert_eq!(a.still, b.still);
    let same = (0..a.shapes.len()).all(|i| !a.still[i] || a.shapes[i] == b.shapes[i]);
    assert!(same, "неподвижное сдвинулось");
}

/// 9.17: человечек ходит по складу, толкает мяч и упирается в стеллаж.
#[test]
fn walker_walks_the_warehouse_pushes_a_ball_and_stops_at_the_rack() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("warehouse-physics.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    // Глаза на 2,5 м над полом: человечек падает и встаёт.
    p.start_walk([0.0, 2.5, 2.5]);
    assert!(p.walking());
    run(&mut p, 1.0);
    let (eye, grounded) = p.walker_eye().unwrap();
    assert!(
        grounded && (eye[1] - EYE_HEIGHT).abs() < 0.03,
        "стоит на полу: {eye:?}"
    );
    // Мяч 2 стоит на пути (0; 0,8).
    let ball = p
        .bodies
        .iter()
        .position(|&(o, _)| s.objects()[o].name == "мяч 2")
        .unwrap();
    let ball_at = |p: &SpacePhysics| p.places()[ball].at;
    let before = ball_at(&p);
    for _ in 0..(4 * 60) {
        p.walk([0.0, 0.0, -1.5], false);
        p.advance(1.0 / 60.0);
    }
    let (eye, _) = p.walker_eye().unwrap();
    let after = ball_at(&p);
    assert!(
        Vec3::from(after).distance(Vec3::from(before)) > 0.3,
        "мяч толкнули: {before:?} → {after:?}"
    );
    // Полки стеллажа — от z = −1,3 до −0,7: дальше −0,4 человечек не проходит.
    assert!(eye[2] > -0.45 && eye[2] < 0.0, "упёрся в стеллаж: {eye:?}");
    assert!(
        (eye[1] - EYE_HEIGHT).abs() < 0.05,
        "не залез на полку: {eye:?}"
    );
    p.stop_walk();
    assert!(p.walker_eye().is_none());
}

#[test]
fn scene_without_bodies_can_still_be_walked() {
    let s = scene(
        r#"(name: "ступень", material: "м", at: (1.5, 0.1, 0.0), shape: Box(size: (1.0, 0.2, 2.0)))"#,
    );
    assert!(SpacePhysics::new(&s).unwrap().is_none());
    let mut p = SpacePhysics::build(&s).unwrap();
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    for _ in 0..90 {
        p.walk([1.5, 0.0, 0.0], false);
        p.advance(1.0 / 60.0);
    }
    let (eye, _) = p.walker_eye().unwrap();
    assert!(
        (eye[1] - EYE_HEIGHT - 0.2).abs() < 0.05,
        "поднялся на ступень: {eye:?}"
    );
}

/// 10.16: земля картой высот твёрдая. Бочки скатываются по склону и лежат на земле,
/// человечек идёт по холмам, ноги у земли.
#[test]
fn barrels_roll_down_the_hills_and_the_walker_climbs_them() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("hills.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let map = s.terrain().unwrap().clone();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    assert_eq!(p.stats().fixed, 16 + 6, "16 кусков земли и 6 предметов");
    let names = ["бочка 1", "бочка 2", "бочка 3"];
    let start: Vec<ObjectPlace> = names.iter().map(|n| place_of(&p, &s, n)).collect();
    for _ in 0..(8 * 60) {
        p.advance(1.0 / 60.0);
    }
    for (name, was) in names.iter().zip(&start) {
        let now = place_of(&p, &s, name);
        let ground = map.height(now.at[0], now.at[2]);
        assert!(
            now.at[1] < was.at[1] - 0.4,
            "«{name}» не скатилась: {was:?} → {now:?}"
        );
        // Лежит на земле: середина над землёй на радиус (с запасом на наклон и кочки).
        assert!(
            (now.at[1] - ground - 0.3).abs() < 0.25,
            "«{name}» не на земле: {now:?}, земля {ground}"
        );
    }
    // Земля физики — та же, что у лучей: луч вниз встречает её на высоте карты, в
    // том числе на стыках кусков (64 м) и посреди ячеек по обе стороны диагонали.
    for (x, z) in [
        (-50.3, 40.7),
        (70.1, -60.2),
        (-0.0, 64.0),
        (64.0, 10.13),
        (33.31, 77.72),
    ] {
        let (_, t) = p
            .world()
            .cast_ray([x, 100.0, z], [0.0, -1.0, 0.0], 200.0)
            .unwrap();
        let h = map.height(x, z);
        assert!(
            (100.0 - t - h).abs() < 2e-3,
            "({x}, {z}): физика {}, карта {h}",
            100.0 - t
        );
    }
    // Человечек: встал над склоном, упал на землю и прошёл 20 м по холмам (в стороне от
    // туннеля 10.18: по z = 10 он заходит в его вход).
    let feet = |p: &SpacePhysics| {
        let (eye, _) = p.walker_eye().unwrap();
        [eye[0], eye[1] - EYE_HEIGHT, eye[2]]
    };
    p.start_walk([-40.0, map.height(-40.0, -10.0) + 3.0, -10.0]);
    for _ in 0..90 {
        p.walk([0.0; 3], false);
        p.advance(1.0 / 60.0);
    }
    let f = feet(&p);
    assert!(
        (f[1] - map.height(f[0], f[2])).abs() < 0.15,
        "не стоит на земле: {f:?}"
    );
    walk_to(&mut p, [-20.0, -10.0], 14.0);
    let f = feet(&p);
    assert!(f[0] > -24.0, "не дошёл: {f:?}");
    assert!(
        (f[1] - map.height(f[0], f[2])).abs() < 0.2,
        "ноги не у земли: {f:?}"
    );
}

/// Ручей «Холмов» (10.20): родник льёт, вода стекает вниз по склону; карта для
/// лучей видит воду над землёй, а правка земли меняет дно воды.
#[test]
fn hills_spring_runs_downhill_and_reaches_the_rays() {
    let scene = SpaceScene::parse(include_str!("../../../scenes/3d/hills.rspace")).unwrap();
    let mut p = SpacePhysics::new(&scene).unwrap().unwrap();
    let map = scene.terrain().unwrap().clone();
    assert_eq!(p.flow().map(|f| f.wet()), Some(0));
    for _ in 0..300 {
        p.advance(1.0 / 60.0);
    }
    let f = p.flow().unwrap();
    assert!(f.wet() > 20, "мокрых клеток {}", f.wet());
    // Бочки в озере (10.22) держатся у поверхности.
    let i = scene
        .objects()
        .iter()
        .position(|o| o.name == "бочка 4")
        .unwrap();
    let barrel = p.places().into_iter().find(|q| q.object == i).unwrap();
    assert!(
        (barrel.at[1] - 2.5).abs() < 0.5,
        "бочка в озере: {barrel:?}"
    );
    let spring = [-8.0, 40.0];
    let ground = map.height(spring[0], spring[1]);
    let s = f
        .sample([spring[0], ground, spring[1]])
        .expect("вода у родника");
    assert!(s.surface > ground);
    // Лучи: сверху над родником — вода материалом «вода», в стороне — земля.
    let rays = scene.terrain_rays().unwrap();
    let surface = p.flow_surface().unwrap();
    let names = &scene.material_names;
    let down = |x: f32, z: f32| {
        rays.hit_with_water(Some(&surface), [x, 80.0, z], [0.0, -1.0, 0.0], 200.0, 0.0)
            .unwrap()
    };
    let hit = down(spring[0], spring[1]);
    assert_eq!(names[hit.material as usize], "вода");
    assert!(80.0 - hit.t > ground);
    let dry = down(-100.0, -100.0);
    assert_ne!(names[dry.material as usize], "вода");
    // Яма у родника: дно воды опустилось вместе с землёй.
    p.edit_terrain(&reyvec_terrain::TerrainEdit::Crater {
        at: spring,
        radius: 3.0,
        depth: 1.5,
    })
    .unwrap();
    let k = {
        let size = p.flow().unwrap().pipes().size();
        let [ox, oz] = map.origin();
        ((spring[1] - oz).round() as usize) * size[0] + (spring[0] - ox).round() as usize
    };
    let bottom = p.flow().unwrap().pipes().ground()[k];
    assert!(
        (bottom - (ground - 1.5)).abs() < 0.05,
        "дно {bottom}, земля {ground}"
    );
}

/// 10.22: лёгкая бочка всплывает и держится у поверхности, тяжёлый камень тонет,
/// человечек в глубокой воде плывёт — голова над водой.
#[test]
fn light_bodies_float_heavy_ones_sink_and_the_walker_swims() {
    let s = SpaceScene::parse(
        r#"(format: "reyvec-space", version: 1,
            materials: [(name: "м", color: (0.5, 0.5, 0.5)), (name: "вода", color: (0.1, 0.3, 0.4))],
            terrain: (
                land: (chunks: (1, 1), shape: Flat(height: 0.0)),
                layers: [(material: "м")],
                water: (level: 3.0, material: "вода", height: 0.05, length: 6.0),
            ),
            objects: [
                (name: "бочка", material: "м", at: (-5.0, 1.0, 0.0), turn: (0.0, 0.0, 90.0),
                    shape: Cylinder(height: 0.8, radius: 0.3, round: 0.03), body: (density: 400.0)),
                (name: "камень", material: "м", at: (5.0, 2.5, 0.0),
                    shape: Box(size: (0.4, 0.4, 0.4)), body: (density: 2500.0)),
            ])"#,
    )
    .unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    p.start_walk([0.0, 1.0 + EYE_HEIGHT, 10.0]);
    run(&mut p, 8.0);
    let places = p.places();
    let barrel = places.iter().find(|q| q.object == 0).unwrap();
    let stone = places.iter().find(|q| q.object == 1).unwrap();
    // Бочка (радиус 0,3, плотность 0,4 воды) сидит в воде чуть меньше чем наполовину.
    assert!(
        (barrel.at[1] - 3.0).abs() < 0.2,
        "бочка не у поверхности: {barrel:?}"
    );
    assert!(stone.at[1] < 0.5, "камень не утонул: {stone:?}");
    assert!(p.water_at([0.0, 1.0, 0.0]).is_some());
    assert!(p.water_at([0.0, 4.0, 0.0]).is_none());
    // Человечек всплыл: глаза над водой, но не выпрыгнул из неё.
    let (eye, _) = p.walker_eye().unwrap();
    assert!(eye[1] > 3.0 && eye[1] < 4.0, "глаза {eye:?}");
    // И плывёт, куда велят.
    for _ in 0..120 {
        p.walk([1.6, 0.0, 0.0], false);
        p.advance(1.0 / 60.0);
    }
    let (moved, _) = p.walker_eye().unwrap();
    assert!(moved[0] > 1.0, "не плывёт: {moved:?}");
    assert!(moved[1] > 3.0, "утонул: {moved:?}");
}

fn door_room() -> SpaceScene {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("door-room.rspace")).unwrap();
    SpaceScene::parse_in(&text, Some(dir)).unwrap()
}

fn place_of(p: &SpacePhysics, s: &SpaceScene, name: &str) -> ObjectPlace {
    let i = s.objects().iter().position(|o| o.name == name).unwrap();
    *p.places().iter().find(|q| q.object == i).unwrap()
}

fn walk_to(p: &mut SpacePhysics, target: [f32; 2], seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        let (eye, _) = p.walker_eye().unwrap();
        let d = Vec3::new(target[0] - eye[0], 0.0, target[1] - eye[2]);
        let wish = if d.length() > 0.05 {
            d.normalize() * 1.6
        } else {
            Vec3::ZERO
        };
        p.walk(wish.to_array(), false);
        p.advance(1.0 / 60.0);
    }
}

/// 9.17б: кнопка открывает дверь, человечек проходит, плита держит вторую дверь,
/// пока на ней стоят, и закрывает её, когда ушли.
#[test]
fn button_opens_the_door_and_the_plate_holds_the_second_one() {
    let s = door_room();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    p.start_walk([0.0, EYE_HEIGHT, 1.2]);
    run(&mut p, 0.5);
    let shut = place_of(&p, &s, "дверь 1");
    assert!(shut.still, "закрытая дверь стоит — в неподвижном");
    // Сквозь закрытую дверь не пройти.
    walk_to(&mut p, [0.0, -1.0], 2.0);
    let (eye, _) = p.walker_eye().unwrap();
    assert!(eye[2] > 0.3, "дверь держит: {eye:?}");
    // Кнопка левее двери на высоте 1,2: смотрим на неё и жмём E.
    let to_button = Vec3::new(-0.95, 1.2, 0.13) - Vec3::from(eye);
    assert_eq!(
        p.press(eye, to_button.to_array()).as_deref(),
        Some("кнопка 1")
    );
    // Мимо кнопки (в стену) — ничего.
    assert_eq!(p.press(eye, [1.0, -0.2, -1.0]), None);
    run(&mut p, 0.4);
    assert!(!place_of(&p, &s, "дверь 1").still, "едет — движется");
    run(&mut p, 0.6);
    let open = place_of(&p, &s, "дверь 1");
    assert!(
        (open.at[0] - 1.22).abs() < 1e-3 && open.still,
        "открыта: {open:?}"
    );
    let events = p.take_events();
    assert!(events.contains(&Event3 {
        name: "кнопка 1".into(),
        signal: Signal::Pressed
    }));
    assert!(events.contains(&Event3 {
        name: "дверь 1".into(),
        signal: Signal::Opened
    }));
    // Проходим к плите и встаём на неё: вторая дверь открывается.
    walk_to(&mut p, [0.0, -1.5], 2.0);
    walk_to(&mut p, [-1.6, -2.2], 2.5);
    run(&mut p, 1.0);
    let d2 = place_of(&p, &s, "дверь 2");
    assert!(
        (d2.at[0] + 1.22).abs() < 1e-3,
        "вторая открыта, пока стоим: {d2:?}"
    );
    // Уходим — через полсекунды и ещё 0,6 с хода закрыта.
    walk_to(&mut p, [0.0, -2.5], 2.0);
    run(&mut p, 1.5);
    let d2 = place_of(&p, &s, "дверь 2");
    assert!(d2.at[0].abs() < 1e-3, "закрылась: {d2:?}");
    let events = p.take_events();
    assert!(events.contains(&Event3 {
        name: "плита".into(),
        signal: Signal::Released
    }));
}

#[test]
fn a_body_on_the_plate_keeps_it_pressed_and_switch_toggles() {
    let s = scene(
        r#"(name: "плита", material: "м", at: (0.0, 0.02, 0.0), shape: Box(size: (0.8, 0.04, 0.8)),
               button: (mode: Plate), wires: [(on: Pressed, to: "дверь", do: Open), (on: Released, to: "дверь", do: Close)]),
           (name: "ящик", material: "м", at: (0.0, 0.6, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
           (name: "дверь", material: "м", at: (3.0, 1.0, 0.0), shape: Box(size: (1.0, 2.0, 0.1)), door: (by: (0.0, 2.0, 0.0), time: 0.5)),
           (name: "свет", material: "м", at: (5.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)),
               button: (mode: Switch), wires: [(on: Pressed, to: "дверь", do: Close)])"#,
    );
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    run(&mut p, 2.0);
    assert!(
        (place_of(&p, &s, "дверь").at[1] - 3.0).abs() < 1e-3,
        "ящик на плите"
    );
    // Переключатель: первый E — Pressed (закрыть), второй — Released (провода нет).
    assert_eq!(
        p.press([5.0, 1.0, 2.0], [0.0, 0.0, -1.0]).as_deref(),
        Some("свет")
    );
    assert_eq!(
        p.press([5.0, 1.0, 2.0], [0.0, 0.0, -1.0]).as_deref(),
        Some("свет")
    );
    let e: Vec<Signal> = p
        .take_events()
        .into_iter()
        .filter(|e| e.name == "свет")
        .map(|e| e.signal)
        .collect();
    assert_eq!(e, vec![Signal::Pressed, Signal::Released]);
    // Далеко (3 м) — не дотянуться; плиту рукой не нажать.
    assert_eq!(p.press([5.0, 1.0, 3.5], [0.0, 0.0, -1.0]), None);
    assert_eq!(p.press([0.0, 1.0, 0.0], [0.0, -1.0, 0.0]), None);
}

/// 9.18: лента роняет коробки в ящик, кнопка её останавливает, мотор крутит
/// Скрипты 3D (10.4): кнопка шлёт сигнал сторожу проводом `do: Signal`, сторож
/// открывает ворота, включает ленту и подбрасывает мячи; метка двигается скриптом;
/// плита подбрасывает ящик, когда рядом человечек.
#[test]
fn tunnel_through_the_hill_has_floor_roof_and_open_entrance() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("hills.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let map = s.terrain().unwrap().clone();
    assert_eq!(map.cuts().len(), 2);
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    assert_eq!(p.stats().fixed, 16 + 6, "куски с вырезами — тоже по телу");
    p.advance(1.0 / 60.0);
    let cast = |p: &SpacePhysics, from: [f32; 3], dir: [f32; 3]| {
        p.world().cast_ray(from, dir, 100.0).map(|(_, t)| t)
    };
    // Над туннелем земля целая: луч сверху — на поверхности карты.
    let top = cast(&p, [0.0, 60.0, 8.0], [0.0, -1.0, 0.0]).unwrap();
    assert!((60.0 - top - map.height(0.0, 8.0)).abs() < 2e-3);
    // В туннеле: пол и свод на радиусе от оси (сетка — с шагом 25 см).
    let axis = 15.5 + (11.5 - 15.5) * 30.0 / 58.0;
    let floor = cast(&p, [0.0, axis, 8.0], [0.0, -1.0, 0.0]).unwrap();
    let roof = cast(&p, [0.0, axis, 8.0], [0.0, 1.0, 0.0]).unwrap();
    assert!((floor - 2.5).abs() < 0.12, "пол {floor}");
    assert!((roof - 2.5).abs() < 0.12, "свод {roof}");
    let wall = cast(&p, [0.0, axis, 8.0], [0.0, 0.0, 1.0]).unwrap();
    assert!((wall - 2.5).abs() < 0.12, "стена {wall}");
    // Вход на западе: сверху луч проходит сквозь убранную поверхность до пола.
    let at = -30.5;
    let ground = map.height(at, 8.0);
    let down = cast(&p, [at, 40.0, 8.0], [0.0, -1.0, 0.0]).unwrap();
    assert!(
        40.0 - down < ground - 1.0,
        "вход открыт: {} против {ground}",
        40.0 - down
    );
    // Грот: под навесом пусто, навес над ним держит.
    let under = cast(&p, [0.0, 17.0, 19.0], [0.0, 1.0, 0.0]).unwrap();
    assert!((under - 2.0).abs() < 0.12, "свод грота {under}");
}

#[test]
fn terrain_edits_rebuild_ground_and_scripts_dig() {
    let dir = std::env::temp_dir().join(format!("reyvec-dig3-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("dig.luau"),
        "local done = false\nfunction update(me, hero, dt)\n  if not done then\n    scene.dig(4, 2, 0, 1.5)\n    scene.fill(-4, 2, 0, 1)\n    done = true\n  end\nend\n",
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        terrain: (land: (chunks: (2, 1), shape: Flat(height: 2.0)), layers: [(material: "м")]),
        objects: [
            (name: "копатель", material: "м", at: (0.0, 6.0, 0.0),
             shape: Sphere(radius: 0.2), script: "dig.luau"),
            // Мир столкновений шагает, только когда в нём есть тело.
            (name: "мяч", material: "м", at: (30.0, 3.0, 0.0), shape: Sphere(radius: 0.3),
             body: ()),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::build(&s).unwrap();
    let down = |p: &SpacePhysics, x: f32, z: f32| {
        let (_, t) = p
            .world()
            .cast_ray([x, 10.0, z], [0.0, -1.0, 0.0], 20.0)
            .unwrap();
        10.0 - t
    };
    // Скрипт: яма шаром и горка; физика их видит, рисованию уходят обе правки.
    run(&mut p, 0.1);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let edits = p.take_terrain_edits();
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert!(
        (down(&p, 4.0, 0.0) - 0.5).abs() < 2e-3,
        "{}",
        down(&p, 4.0, 0.0)
    );
    assert!(
        (down(&p, -4.0, 0.0) - 3.0).abs() < 2e-3,
        "{}",
        down(&p, -4.0, 0.0)
    );
    assert_eq!(p.terrain_height(4.0, 0.0), Some(0.5));
    assert!((down(&p, 10.0, 0.0) - 2.0).abs() < 1e-3, "дальше ямы ровно");
    // Правка от рисования: воронка на стыке кусков (x = 0) перестраивает оба.
    let crater = reyvec_terrain::TerrainEdit::Crater {
        at: [0.0, 0.0],
        radius: 2.0,
        depth: 1.0,
    };
    assert_eq!(p.edit_terrain(&crater), Ok(true));
    assert!(
        p.take_terrain_edits().is_empty(),
        "правка рисования назад не идёт"
    );
    for x in [-0.6, 0.0, 0.6] {
        let want = p.terrain_height(x, 0.3).unwrap();
        assert!(want < 1.9);
        assert!((down(&p, x, 0.3) - want).abs() < 2e-3, "x {x}");
    }
    assert_eq!(p.stats().fixed, 2, "куски заменены, а не добавлены");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scripts_drive_the_3d_room() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("script-room.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    run(&mut p, 0.5);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    assert_eq!(p.stats().scripts, 3);
    // Метка плавает: её место — от скрипта.
    let y0 = place_of(&p, &s, "метка").at[1];
    run(&mut p, 0.4);
    let y1 = place_of(&p, &s, "метка").at[1];
    assert!((y1 - y0).abs() > 1e-3, "метка двигается: {y0} → {y1}");
    // Кнопка: сигнал сторожу. Ворота открываются, мячи взлетают через секунду.
    assert_eq!(
        p.press([3.0, 1.2, -1.0], [1.0, 0.0, 0.0]).as_deref(),
        Some("кнопка")
    );
    let mut top: f32 = 0.0;
    for _ in 0..120 {
        run(&mut p, 1.0 / 60.0);
        top = top.max(place_of(&p, &s, "мяч 1").at[1]);
    }
    assert!(
        place_of(&p, &s, "ворота").at[0] > 1.3,
        "ворота открыты: {:?}",
        place_of(&p, &s, "ворота").at
    );
    assert!(top > 1.0, "мяч подбросило: выше всего {top}");
    let m = place_of(&p, &s, "метка").at[1];
    assert!(m < 1.75, "метка опустилась у открытых ворот: {m}");
    // Плита: человечек встаёт рядом — ящик взлетает.
    p.start_walk([-2.2, 1.62, -1.0]);
    let mut crate_top: f32 = 0.0;
    for _ in 0..90 {
        run(&mut p, 1.0 / 60.0);
        crate_top = crate_top.max(place_of(&p, &s, "ящик").at[1]);
    }
    assert!(
        crate_top > 0.6,
        "ящик подбросило: выше всего {crate_top}, ошибки {:?}, человечек {:?}",
        p.script_errors(),
        p.walker_eye()
    );
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
}

/// Нагрузка 3D (10.3): 300 тел падают в яму, мешалки ворошат кучу — тела не
/// засыпают, никто не вылетает сквозь пол и борта.
#[test]
fn stress_pit_keeps_300_bodies_moving() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("physics-stress.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    assert_eq!(p.stats().bodies, 300);
    run(&mut p, 10.0);
    let st = p.stats();
    assert!(
        st.awake >= 150,
        "мешалки держат кучу в движении: не спят {}",
        st.awake
    );
    let bodies: Vec<usize> = s
        .objects()
        .iter()
        .enumerate()
        .filter(|(_, o)| o.body.is_some())
        .map(|(k, _)| k)
        .collect();
    for q in p.places().iter().filter(|q| bodies.contains(&q.object)) {
        assert!(q.at[1] > 0.0, "тело под полом: {:?}", q.at);
        assert!(
            q.at[0].abs() < 4.2 && q.at[2].abs() < 4.2,
            "тело вылетело из ямы: {:?}",
            q.at
        );
    }
    eprintln!(
        "нагрузка 3D: не спят {}, шаг {:.2} мс",
        st.awake, st.step_ms
    );
}

/// мешалку, калитка поворачивается на петлях.
#[test]
fn conveyor_drops_boxes_into_the_crate() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("conveyor.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    let boxes: Vec<usize> = (1..=8)
        .map(|k| {
            s.objects()
                .iter()
                .position(|o| o.name == format!("коробка {k}"))
                .unwrap()
        })
        .collect();
    let in_crate = |p: &SpacePhysics| {
        boxes
            .iter()
            .filter(|&&o| {
                let at = p.places().iter().find(|q| q.object == o).unwrap().at;
                (2.05..3.8).contains(&at[0]) && at[2].abs() < 0.55 && at[1] < 0.7
            })
            .count()
    };
    // Кнопка: стоп. За 2 с коробки не сдвигаются.
    run(&mut p, 1.0);
    let before = place_of(&p, &s, "коробка 8").at[0];
    assert_eq!(
        p.press([-3.0, 1.0, 2.0], [0.0, 0.0, -1.0]).as_deref(),
        Some("кнопка ленты")
    );
    run(&mut p, 2.0);
    let stopped = place_of(&p, &s, "коробка 8").at[0];
    assert!(
        (stopped - before).abs() < 0.15,
        "лента стоит (доезжает по инерции): {before} → {stopped}"
    );
    // Ещё раз — поехала: за 10 с все коробки в ящике.
    p.press([-3.0, 1.0, 2.0], [0.0, 0.0, -1.0]);
    let turn0 = place_of(&p, &s, "мешалка").turn;
    run(&mut p, 10.0);
    let n = in_crate(&p);
    assert!(n >= 7, "в ящике {n} из 8");
    // Мешалка крутится (движущаяся), мячи разлетелись.
    let mixer = place_of(&p, &s, "мешалка");
    assert!(!mixer.still);
    assert!(
        (mixer.turn[1] - turn0[1]).abs() > 1.0,
        "{turn0:?} → {mixer:?}"
    );
    // Калитка: толкнули сбоку — повернулась, но петли на месте.
    let gate = s
        .objects()
        .iter()
        .position(|o| o.name == "калитка")
        .unwrap();
    let k = p.bodies.iter().position(|&(o, _)| o == gate).unwrap();
    let id = p.bodies[k].1;
    p.blast([-1.8, 0.6, -1.0], 1.5, 4.0);
    run(&mut p, 1.5);
    let at = p.world.place(id).unwrap().0;
    let hinge = Vec3::new(-2.4, 0.56, -1.6);
    let d = Vec3::new(at[0], 0.56, at[2]).distance(hinge);
    assert!((d - 0.4).abs() < 0.05, "держится на петлях: {at:?}");
    assert!(
        Vec3::from(at).distance(Vec3::new(-2.0, 0.56, -1.6)) > 0.1,
        "повернулась: {at:?}"
    );
}

#[test]
fn wire_mistakes_are_named() {
    let head = r#"(format: "reyvec-space", version: 1, materials: [(name: "м", color: (0.5, 0.5, 0.5))], objects: ["#;
    let bad = |objects: &str| SpaceScene::parse(&format!("{head}{objects}])")).unwrap_err();
    let e = bad(
        r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Pressed, to: "нет", do: Open)])"#,
    );
    assert!(e.contains("такого предмета нет"), "{e}");
    let e = bad(
        r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Pressed, to: "к", do: Open)])"#,
    );
    assert!(e.contains("это не дверь"), "{e}");
    let e = bad(
        r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), wires: [(on: Pressed, to: "к", do: Open)])"#,
    );
    assert!(e.contains("нет button"), "{e}");
    let e = bad(r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), door: (), body: ())"#);
    assert!(e.contains("не бывает телом"), "{e}");
    let e = bad(
        r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Pressed, to: "к", do: Signal)])"#,
    );
    assert!(e.contains("нет скрипта"), "{e}");
    // Слова логики общие с 2D (С.0), но объём пока умеет не все.
    let e = bad(
        r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Touched, to: "к", do: Open)])"#,
    );
    assert!(e.contains("в 3D пока есть Pressed"), "{e}");
    let e = bad(
        r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Pressed, to: "к", do: Count)])"#,
    );
    assert!(e.contains("в 3D пока есть Open"), "{e}");
}

#[test]
fn blast_wakes_the_pile() {
    let s = scene(
        r#"(name: "a", material: "м", at: (0.0, 0.15, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
           (name: "b", material: "м", at: (0.0, 0.45, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ())"#,
    );
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    run(&mut p, 3.0);
    assert_eq!(p.stats().awake, 0);
    assert_eq!(p.blast([0.5, 0.2, 0.0], 2.0, 6.0), 2);
    run(&mut p, 0.3);
    let moved = p.places().iter().all(|q| q.at[0] < -0.2);
    assert!(moved, "{:?}", p.places());
}

#[test]
fn bad_bodies_are_named() {
    let head = r#"(format: "reyvec-space", version: 1, materials: [(name: "м", color: (0.5, 0.5, 0.5))], objects: ["#;
    let e = SpaceScene::parse(&format!(
        r#"{head}(name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0), body: ())])"#
    ))
    .unwrap_err();
    assert!(e.contains("«пол»") && e.contains("плоскости"), "{e}");
    let e = SpaceScene::parse(&format!(
        r#"{head}(name: "ящик", material: "м", shape: Sphere(radius: 0.1), spin: (0.0, 10.0, 0.0), body: ())])"#
    ))
    .unwrap_err();
    assert!(e.contains("движение задаёт физика"), "{e}");
    let e = SpaceScene::parse(&format!(
        r#"{head}(name: "ящик", material: "м", shape: Sphere(radius: 0.1), body: (density: 0.0))])"#
    ))
    .unwrap_err();
    assert!(e.contains("density"), "{e}");
}

#[test]
fn debug_view_lights_the_wire_and_names_states() {
    let s = scene(
        r#"(name: "свет", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)),
               button: (mode: Switch), wires: [(on: Pressed, to: "дверь", do: Open)]),
           (name: "дверь", material: "м", at: (3.0, 1.0, 0.0), shape: Box(size: (1.0, 2.0, 0.1)), door: (by: (0.0, 2.0, 0.0), time: 0.5)),
           (name: "ящик", material: "м", at: (1.0, 0.5, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ())"#,
    );
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    run(&mut p, 0.1);
    let eye = [0.0, 1.0, 2.0];
    let v = p.debug_view(eye, 20.0);
    assert_eq!(v.lines.count(DebugKind::Wire), 1, "провод молчит");
    assert_eq!(v.lines.count(DebugKind::WireLive), 0);
    assert!(v.lines.count(DebugKind::Moving) + v.lines.count(DebugKind::Asleep) >= 12);
    assert!(v.lines.count(DebugKind::Kinematic) >= 12, "дверь");
    assert!(
        v.labels.iter().any(|(_, t)| t == "дверь: закрыта"),
        "{:?}",
        v.labels
    );
    assert!(v.labels.iter().any(|(_, t)| t == "свет: отпущена"));
    assert_eq!(p.press(eye, [0.0, 0.0, -1.0]).as_deref(), Some("свет"));
    run(&mut p, 0.1);
    let v = p.debug_view(eye, 20.0);
    assert_eq!(v.lines.count(DebugKind::WireLive), 1, "сигнал прошёл");
    assert!(
        v.labels.iter().any(|(_, t)| t == "дверь: открывается"),
        "{:?}",
        v.labels
    );
    assert!(v.labels.iter().any(|(_, t)| t == "свет: нажата"));
    // Через секунду провод гаснет.
    run(&mut p, 1.2);
    let v = p.debug_view(eye, 20.0);
    assert_eq!(v.lines.count(DebugKind::WireLive), 0);
    assert!(v.labels.iter().any(|(_, t)| t == "дверь: открыта"));
}

/// `scene.hide` и `scene.show` в 3D (С.6): спрятанная полка не держит ящик и уходит из
/// кадра, показанная снова — держит; сохранение помнит спрятанное.
#[test]
fn a_script_hides_a_shelf_and_the_crate_falls() {
    let dir = std::env::temp_dir().join(format!("reyvec-hide3d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("hider.luau"),
        r#"
function on_signal(me, name, from)
    if name == "hide" then scene.hide("полка") end
    if name == "show" then scene.show("полка") end
end
function update(me, hero, dt) end
"#,
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "полка", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (2.0, 0.2, 2.0))),
            (name: "ящик", material: "м", at: (0.0, 1.4, 0.0), shape: Box(size: (0.4, 0.4, 0.4)), body: (density: 300.0)),
            (name: "сторож", material: "м", at: (5.0, 1.0, 0.0), shape: Sphere(radius: 0.1), script: "hider.luau"),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    let shelf = s.objects().iter().position(|o| o.name == "полка").unwrap();
    let send = |p: &mut SpacePhysics, name: &str| {
        let sys = p.scripts.as_mut().unwrap();
        let k = sys.by_name("сторож").unwrap();
        sys.send(k, name, "проверка");
    };
    run(&mut p, 1.0);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let on_shelf = place_of(&p, &s, "ящик").at[1];
    assert!((on_shelf - 1.3).abs() < 0.05, "ящик на полке: {on_shelf}");
    assert!(p.hidden().is_empty());

    send(&mut p, "hide");
    run(&mut p, 1.5);
    assert_eq!(p.hidden(), vec![shelf]);
    let on_floor = place_of(&p, &s, "ящик").at[1];
    assert!(
        (on_floor - 0.2).abs() < 0.05,
        "ящик упал на пол: {on_floor}"
    );
    // Кадр спрятанного не рисует.
    let mut frame = s.frame_with(0.0, &p.places());
    let all = frame.shapes.len();
    assert!(frame.remove_objects(&p.hidden())[shelf]);
    assert_eq!(frame.shapes.len(), all - 1);

    // Сохранение помнит спрятанное.
    let save = p.save();
    assert_eq!(save.hidden, vec![(shelf, "полка".to_owned())]);
    send(&mut p, "show");
    run(&mut p, 0.2);
    assert!(p.hidden().is_empty());
    p.load(&save).unwrap();
    assert_eq!(p.hidden(), vec![shelf]);

    // Показанная снова полка снова держит: ящик, поставленный над ней, не проваливается.
    send(&mut p, "show");
    run(&mut p, 0.2);
    let id = p.bodies[0].1;
    p.world.set_body(
        id,
        [0.0, 1.6, 0.0],
        [0.0, 0.0, 0.0, 1.0],
        [0.0; 3],
        [0.0; 3],
    );
    run(&mut p, 1.5);
    let again = place_of(&p, &s, "ящик").at[1];
    assert!((again - 1.3).abs() < 0.05, "ящик снова на полке: {again}");
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let _ = std::fs::remove_dir_all(&dir);
}

/// С.6б: `scene.ray` с шестью-семью числами — луч в объёме. Видит полку сверху и пол
/// сбоку от неё, называет предмет, спрятанное не видит.
#[test]
fn a_script_ray_finds_things_in_the_volume() {
    let dir = std::env::temp_dir().join(format!("reyvec-ray3d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("eye.luau"),
        r#"
function on_signal(me, name, from)
    if name == "hide" then scene.hide("полка") end
end
function update(me, hero, dt)
    local hit = scene.ray(0, 3, 0, 0, -1, 0, 10)
    scene.set(me, "what", hit and hit.name or "ничего")
    scene.set(me, "y", hit and hit.y or -1)
    scene.set(me, "ny", hit and hit.ny or 0)
    scene.set(me, "dist", hit and hit.dist or -1)
    local far = scene.ray(0, 3, 0, 0, 1, 0)
    scene.set(me, "sky", far == nil)
    local side = scene.ray(-4, 1.1, 0, 1, 0, 0, 2)
    scene.set(me, "short", side == nil)
end
"#,
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "полка", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (2.0, 0.2, 2.0))),
            (name: "глаз", material: "м", at: (5.0, 1.0, 0.0), shape: Sphere(radius: 0.1), script: "eye.luau"),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    let eye = s.objects().iter().position(|o| o.name == "глаз").unwrap();
    let prop = |p: &SpacePhysics, key: &str| p.scripts.as_ref().unwrap().props[eye][key].clone();
    run(&mut p, 0.2);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    assert_eq!(prop(&p, "what"), crate::Prop::Text("полка".into()));
    let (y, ny, dist) = (
        prop(&p, "y").number().unwrap(),
        prop(&p, "ny").number().unwrap(),
        prop(&p, "dist").number().unwrap(),
    );
    assert!((y - 1.1).abs() < 0.01, "верх полки: {y}");
    assert!((ny - 1.0).abs() < 0.01, "нормаль вверх: {ny}");
    assert!((dist - 1.9).abs() < 0.01, "до полки: {dist}");
    assert_eq!(prop(&p, "sky"), crate::Prop::Flag(true), "вверх — пусто");
    assert_eq!(
        prop(&p, "short"),
        crate::Prop::Flag(true),
        "короткий луч не достал"
    );

    // Спрятанную полку луч не видит: дальше пол.
    let sys = p.scripts.as_mut().unwrap();
    let k = sys.by_name("глаз").unwrap();
    sys.send(k, "hide", "проверка");
    run(&mut p, 0.2);
    assert_eq!(prop(&p, "what"), crate::Prop::Text("пол".into()));
    let dist = prop(&p, "dist").number().unwrap();
    assert!((dist - 3.0).abs() < 0.01, "до пола: {dist}");
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let _ = std::fs::remove_dir_all(&dir);
}

/// С.6в: `scene.sound` и `scene.shake` в скриптах 3D — звук уходит программе, тряска
/// затухает за свой срок.
#[test]
fn a_script_plays_a_sound_and_shakes_the_camera() {
    let dir = std::env::temp_dir().join(format!("reyvec-cue3d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("bell.luau"),
        r#"
function on_signal(me, name, from)
    scene.sound("metal", me.x, me.y, 1.5)
    scene.shake(0.1, 0.5)
    scene.burst("wood", me.x, me.y)
end
function update(me, hero, dt) end
"#,
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "колокол", material: "м", at: (2.0, 1.0, 0.0), shape: Sphere(radius: 0.1), script: "bell.luau"),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    run(&mut p, 0.1);
    assert!(p.take_cues().is_empty());
    assert_eq!(p.shake(), 0.0);

    let sys = p.scripts.as_mut().unwrap();
    let k = sys.by_name("колокол").unwrap();
    sys.send(k, "бом", "проверка");
    p.advance(1.0 / 60.0);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let cues = p.take_cues();
    assert_eq!(
        cues,
        vec![crate::GameEvent::Cue {
            at: [2.0, 1.0],
            cue: crate::Cue::Metal,
            power: 1.5,
            dir: 0.0,
            sound: true,
            burst: false,
        }]
    );
    assert!(
        (p.shake() - 0.1).abs() < 1e-4,
        "тряска началась: {}",
        p.shake()
    );
    run(&mut p, 0.25);
    let half = p.shake();
    assert!(half > 0.03 && half < 0.07, "тряска затухает: {half}");
    run(&mut p, 0.4);
    assert_eq!(p.shake(), 0.0);
    assert!(p.take_cues().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Кам.1: `scene.camera("имя", секунды)` в скрипте 3D включает камеру уровня,
/// `scene.camera()` — обратно к камере героя.
#[test]
fn a_script_switches_the_level_camera() {
    let dir = std::env::temp_dir().join(format!("reyvec-shot3d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lever.luau"),
        r#"
function on_signal(me, name, from)
    if name == "к воротам" then scene.camera("ворота", 1.5) else scene.camera() end
end
function update(me, hero, dt) end
"#,
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1,
        cameras: [(name: "ворота", eye: (8.0, 3.0, 0.0), look_at: (0.0, 1.0, 0.0))],
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "рычаг", material: "м", at: (2.0, 1.0, 0.0), shape: Sphere(radius: 0.1), script: "lever.luau"),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    run(&mut p, 0.1);
    assert_eq!(p.shot(), None);
    let sys = p.scripts.as_mut().unwrap();
    let k = sys.by_name("рычаг").unwrap();
    sys.send(k, "к воротам", "проверка");
    p.advance(1.0 / 60.0);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    assert_eq!(p.shot(), Some(("ворота".to_owned(), Some(1.5))));
    let sys = p.scripts.as_mut().unwrap();
    sys.send(k, "назад", "проверка");
    p.advance(1.0 / 60.0);
    assert_eq!(p.shot(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Зф.2: `scene.acoustics` в скрипте 3D меняет акустику сцены, без заготовки —
/// обратно к файлу; ошибка в имени не ломает скрипт и не меняет акустику.
#[test]
fn a_script_sets_the_acoustics_in_3d() {
    use reyvec_frame::Acoustics;
    let dir = std::env::temp_dir().join(format!("reyvec-zf2-3d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("bell.luau"),
        r#"
function on_signal(me, name, from)
    if name == "зал" then scene.acoustics("hall", { echo = 0.6 }) end
    if name == "опечатка" then scene.acoustics("болото") end
    if name == "назад" then scene.acoustics() end
end
function update(me, hero, dt) end
"#,
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1, acoustics: "room",
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "колокол", material: "м", at: (2.0, 1.0, 0.0), shape: Sphere(radius: 0.1), script: "bell.luau"),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    assert_eq!(s.acoustics, Acoustics::ROOM);
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    run(&mut p, 0.1);
    assert_eq!(p.script_acoustics(), None);
    let hall = Acoustics {
        echo: 0.6,
        ..Acoustics::HALL
    };
    for (signal, want) in [
        ("зал", Some(hall)),
        ("опечатка", Some(hall)),
        ("назад", None),
    ] {
        let sys = p.scripts.as_mut().unwrap();
        let k = sys.by_name("колокол").unwrap();
        sys.send(k, signal, "проверка");
        p.advance(1.0 / 60.0);
        assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
        assert_eq!(p.script_acoustics(), want, "после «{signal}»");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Зф.2: в сцене «3D» уши под водой с волнами — глухо, в зоне — её акустика, снаружи —
/// акустика файла.
#[test]
fn underwater_and_zones_in_3d() {
    use reyvec_frame::Acoustics;
    let mut g = crate::Game3d::new();
    let scene = g.load(
        r#"(format: "reyvec-space", version: 1, acoustics: "hall",
            materials: [(name: "м", color: (0.5, 0.5, 0.5)), (name: "вода", color: (0.1, 0.3, 0.4))],
            terrain: (
                land: (chunks: (1, 1), shape: Flat(height: 0.0)),
                layers: [(material: "м")],
                water: (level: 3.0, material: "вода", height: 0.05, length: 6.0),
            ),
            sound_zones: [(at: (20.0, 6.0, 0.0), size: (4.0, 4.0, 4.0), acoustics: "cave")],
        )"#,
        None,
    );
    assert!(scene.is_some(), "{:?}", g.error());
    assert_eq!(g.acoustics([0.0, 1.0, 0.0], 0.0), Acoustics::UNDERWATER);
    assert_eq!(g.acoustics([0.0, 8.0, 0.0], 0.0), Acoustics::HALL);
    assert_eq!(g.acoustics([20.0, 6.0, 0.0], 0.0), Acoustics::CAVE);
}

/// С.6г: `scene.spawn` в скриптах 3D — образец в мире не виден, скрипт бросает его копии;
/// запас кончился — берётся самая старая, через `life` секунд копия исчезает.
#[test]
fn a_script_spawns_bodies_from_a_sample() {
    let dir = std::env::temp_dir().join(format!("reyvec-spawn3d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("gun.luau"),
        r#"
function on_signal(me, name, from)
    if name == "раз" then scene.spawn("ядро", 0, 2, 0) end
    if name == "вбок" then scene.spawn("ядро", 3, 2, 0, 2, 0, 0) end
end
function update(me, hero, dt) end
"#,
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "ядро", material: "м", at: (0.0, 50.0, 0.0), shape: Sphere(radius: 0.2),
                body: (density: 500.0), spawn: (max: 2, life: 1.0)),
            (name: "пушка", material: "м", at: (5.0, 1.0, 0.0), shape: Sphere(radius: 0.1), script: "gun.luau"),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    assert_eq!(s.objects().len(), 5, "две копии образца в конце списка");
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    let send = |p: &mut SpacePhysics, name: &str| {
        let sys = p.scripts.as_mut().unwrap();
        let k = sys.by_name("пушка").unwrap();
        sys.send(k, name, "проверка");
    };
    let height = |p: &SpacePhysics, object: usize| {
        let id = p.bodies.iter().find(|(o, _)| *o == object).unwrap().1;
        p.world.place(id).unwrap().0
    };
    run(&mut p, 0.2);
    // Образец и обе копии спрятаны и не падают.
    assert_eq!(p.hidden(), vec![1, 3, 4]);
    assert!((height(&p, 1)[1] - 50.0).abs() < 1e-3);

    send(&mut p, "раз");
    run(&mut p, 0.5);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    assert_eq!(p.hidden(), vec![1, 4]);
    let y = height(&p, 3)[1];
    assert!(y < 1.5 && y > 0.1, "ядро падает: {y}");

    // Вторая копия летит вбок; третьей нет — берётся самая старая (первая).
    send(&mut p, "вбок");
    run(&mut p, 0.3);
    assert_eq!(p.hidden(), vec![1]);
    assert!(height(&p, 4)[0] > 3.3, "ядро летит вбок");
    send(&mut p, "раз");
    run(&mut p, 0.1);
    assert!(height(&p, 3)[1] > 1.5, "старая копия брошена заново");

    // Через `life` секунд копии исчезают.
    run(&mut p, 1.2);
    assert_eq!(p.hidden(), vec![1, 3, 4]);

    // Образцу нужно тело.
    let bad = text.replace("body: (density: 500.0), ", "");
    let e = SpaceScene::parse_in(&bad, Some(&dir)).unwrap_err();
    assert!(e.contains("spawn"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Жн.24: у героя от третьего лица лестница с меткой «лестница» ведёт вверх на
/// площадку, а на уступ в 1,2 м он влезает; человечек без героя — нет.
#[test]
fn hero_climbs_the_ladder_and_the_ledge() {
    let text = |hero: &str| {
        format!(
            r#"(format: "reyvec-space", version: 1, {hero}
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [
                (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                (name: "площадка", material: "м", at: (0.0, 1.25, -3.0), shape: Box(size: (2.0, 2.5, 2.0))),
                (name: "лестница", material: "м", tags: ["лестница"], at: (0.0, 1.25, -1.9), shape: Box(size: (0.8, 2.5, 0.2))),
                (name: "уступ", material: "м", at: (4.0, 0.6, 0.0), shape: Box(size: (2.0, 1.2, 2.0))),
            ])"#
        )
    };
    let hero = SpaceScene::parse(&text("hero: (at: (0.0, 0.0, 0.0)),")).unwrap();
    let mut p = SpacePhysics::build(&hero).unwrap();
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    walk_to(&mut p, [0.0, -3.0], 4.0);
    let (eye, _) = p.walker_eye().unwrap();
    assert!(
        eye[1] - EYE_HEIGHT > 2.4,
        "на площадке по лестнице: {eye:?}"
    );
    // Уступ: с земли к нему — и он наверху.
    p.start_walk([2.0, EYE_HEIGHT, 0.0]);
    walk_to(&mut p, [4.0, 0.0], 3.0);
    let (eye, _) = p.walker_eye().unwrap();
    assert!(
        (eye[1] - EYE_HEIGHT - 1.2).abs() < 0.08,
        "на уступе: {eye:?}"
    );
    // Без героя — не лазает.
    let plain = SpaceScene::parse(&text("")).unwrap();
    let mut p = SpacePhysics::build(&plain).unwrap();
    p.start_walk([2.0, EYE_HEIGHT, 0.0]);
    walk_to(&mut p, [4.0, 0.0], 3.0);
    let (eye, _) = p.walker_eye().unwrap();
    assert!(eye[1] - EYE_HEIGHT < 0.1, "внизу: {eye:?}");
}

/// Жн.16 в 3D: оружие героя из таблицы предметов — урон `uron` и длина `dlina`: меч
/// достаёт врага в 2,5 м и убивает его с двух жизней одним ударом.
#[test]
fn hero_weapon_comes_from_the_items_table() {
    let dir = std::env::temp_dir().join(format!("reyvec-weapon3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(
        dir.join("data/predmety.rtable"),
        r#"(format: "reyvec-table", version: 1, title: "Предметы",
        columns: [(id: "name", title: "Название", kind: Text),
            (id: "uron", title: "Урон", kind: Int(min: 0)),
            (id: "dlina", title: "Длина", kind: Float(min: 0))],
        rows: [(id: "mech", values: {"name": "Меч", "uron": 2, "dlina": 3.0})])"#,
    )
    .unwrap();
    let text = |weapon: &str| {
        format!(
            r#"(format: "reyvec-space", version: 1, hero: (at: (0.0, 0.0, 0.0), weapon: "{weapon}"),
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [
                (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                (name: "слизень", material: "м", at: (0.0, 0.0, 2.5), shape: Sphere(radius: 0.3),
                 npc: (act: Follow, speed: 0.0, sees: 0.0, health: 2)),
            ])"#
        )
    };
    let strike = |weapon: &str| {
        let s = SpaceScene::parse_in(&text(weapon), Some(&dir)).unwrap();
        let mut p = SpacePhysics::build(&s).unwrap();
        p.start_walk([0.0, EYE_HEIGHT, 0.0]);
        p.walk([0.0, 0.0, 0.3], false);
        for _ in 0..4 {
            p.advance(1.0 / 60.0);
        }
        p.walk([0.0; 3], false);
        for _ in 0..20 {
            p.advance(1.0 / 60.0);
        }
        let hit = p.strike();
        let broken = p
            .take_events()
            .iter()
            .any(|e| e.name == "слизень" && e.signal == reyvec_frame::Signal::Broken);
        (hit, broken)
    };
    assert_eq!(strike(""), (0, false), "руками не достаёт");
    assert_eq!(strike("mech"), (1, true), "меч достаёт и убивает");
}

/// Жн.24: закрытый уступ у героя 3D открывает память игры, как у героя 2D: пока
/// скрипт не записал `ability.ledge`, герой стоит у уступа внизу.
#[test]
fn locked_ledge_opens_from_game_memory() {
    let dir = std::env::temp_dir().join(format!("reyvec-ledge3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("open.luau"),
        "local t = 0\nfunction update(me, hero, dt)\n  t = t + dt\n  if t > 3 then progress.set(\"ability.ledge\", true) end\nend\n",
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1,
        hero: (at: (2.0, 0.0, 0.0), locked: ["ledge"]),
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "уступ", material: "м", at: (4.0, 0.6, 0.0), shape: Box(size: (2.0, 1.2, 2.0))),
            (name: "ключ", material: "м", at: (-5.0, 3.0, 0.0), shape: Sphere(radius: 0.1),
             script: "open.luau"),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::build(&s).unwrap();
    p.start_walk([2.0, EYE_HEIGHT, 0.0]);
    walk_to(&mut p, [4.0, 0.0], 2.5);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let (eye, _) = p.walker_eye().unwrap();
    assert!(eye[1] - EYE_HEIGHT < 0.1, "закрыто — внизу: {eye:?}");
    walk_to(&mut p, [4.0, 0.0], 3.0);
    let (eye, _) = p.walker_eye().unwrap();
    assert!(
        (eye[1] - EYE_HEIGHT - 1.2).abs() < 0.08,
        "открыто — на уступе: {eye:?}"
    );
}

/// Жн.24: рывок героя 3D закрыт, пока память игры не даст `ability.dash`; открытый
/// уносит туда, куда герой смотрит, а второй уровень — дальше первого.
#[test]
fn hero_dash_opens_from_memory_and_grows_with_level() {
    let text = r#"(format: "reyvec-space", version: 1,
        hero: (at: (0.0, 0.0, 0.0), dash: 0.2, locked: ["dash"]),
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
        ])"#;
    let s = SpaceScene::parse_in(text, None).unwrap();
    let run = |level: i64| {
        let mut p = SpacePhysics::build(&s).unwrap();
        if level > 0 {
            let memory = p.memory();
            let mut m = reyvec_script::lock_progress(&memory);
            m.set(
                reyvec_script::Layer::Game,
                "ability.dash",
                reyvec_script::Value::Int(level),
            );
        }
        p.start_walk([0.0, EYE_HEIGHT, 0.0]);
        // Шаг вдоль +x, чтобы герой смотрел туда, и стоп.
        for _ in 0..20 {
            p.walk([1.0, 0.0, 0.0], false);
            p.advance(1.0 / 60.0);
        }
        for _ in 0..30 {
            p.walk([0.0; 3], false);
            p.advance(1.0 / 60.0);
        }
        let x0 = p.walker_eye().unwrap().0[0];
        let ok = p.dash();
        for _ in 0..40 {
            p.walk([0.0; 3], false);
            p.advance(1.0 / 60.0);
        }
        (ok, p.walker_eye().unwrap().0[0] - x0)
    };
    let (shut, _) = run(0);
    assert!(!shut, "закрыт — нет рывка");
    let (one, d1) = run(1);
    let (two, d2) = run(2);
    assert!(one && two);
    assert!(d1 > 2.0, "рывок вдоль взгляда: {d1}");
    assert!(d2 > d1 + 0.5, "второй уровень дальше: {d1} → {d2}");
}

/// Жн.25: на ходу ноги качаются навстречу друг другу вокруг бедра (бедро стоит на
/// месте), тело подпрыгивает; в прыжке и на уступе — позы из файла.
#[test]
fn hero_limbs_swing_on_the_move_and_pose_in_the_air() {
    let leg = |phase: f32| reyvec_space::Limb3Entry {
        body: "нога".into(),
        pivot: [0.1, 0.7, 0.0],
        phase,
        ..Default::default()
    };
    let m = HeroMotion {
        feet: Vec3::new(1.0, 0.0, 2.0),
        heading: std::f32::consts::FRAC_PI_2,
        stride: std::f32::consts::FRAC_PI_2,
        speed: 1.6,
        grounded: true,
        climbing: false,
        strike: 0.0,
    };
    let pose = hero_pose(m);
    assert!(
        (pose.body.y - 0.04).abs() < 1e-4,
        "подпрыгнул: {:?}",
        pose.body
    );
    let angle = |q: Quat| {
        let (axis, a) = (pose.turn.inverse() * q).to_axis_angle();
        a.to_degrees() * axis.x.signum()
    };
    let (at_l, q_l) = pose.limb(&leg(0.0));
    let (_, q_r) = pose.limb(&leg(0.5));
    assert!(
        (angle(q_l) - 30.0).abs() < 0.5,
        "левая вперёд: {}",
        angle(q_l)
    );
    assert!(
        (angle(q_r) + 30.0).abs() < 0.5,
        "правая назад: {}",
        angle(q_r)
    );
    // Бедро на месте: точка pivot у ноги там же, где у тела.
    let hip = Vec3::new(0.1, 0.7, 0.0);
    assert!((at_l + q_l * hip - (pose.body + pose.turn * hip)).length() < 1e-4);
    // В воздухе и на уступе — позы.
    let air = hero_pose(HeroMotion {
        grounded: false,
        ..m
    });
    assert!((angle(air.limb(&leg(0.0)).1) + 20.0).abs() < 0.5);
    assert_eq!(air.body, m.feet);
    let up = hero_pose(HeroMotion {
        climbing: true,
        ..m
    });
    assert!((angle(up.limb(&leg(0.0)).1).abs() - 150.0).abs() < 0.5);
    // Стоит — ноги прямо.
    let still = hero_pose(HeroMotion { speed: 0.0, ..m });
    assert!(angle(still.limb(&leg(0.0)).1).abs() < 0.01);
}

/// Жн.25: герой-модель со скелетом едет за человечком и играет анимацию того, что
/// делает: стоит — `Idle` по часам, идёт — `Walk` в такт шагам, в воздухе — `Jump`.
/// Без человечка модель стоит, где записана.
#[test]
fn hero_model_plays_what_the_hero_does() {
    let dir = std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/modeli"
    ));
    let s = SpaceScene::parse_in(
        r#"(format: "reyvec-space", version: 1,
        hero: (at: (0.0, 0.0, 0.0), model: (mesh: "страж", idle: "Idle", walk: "Walk", air: "Jump", strike: "Strike")),
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [(name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0))],
        meshes: [(name: "страж", mesh: Model(file: "strazh.glb"), at: (5.0, 0.0, 5.0))])"#,
        Some(&dir),
    )
    .unwrap();
    let clip = |name: &str| s.mesh_clip(0, name).unwrap().0;
    let mut p = SpacePhysics::build(&s).unwrap();
    assert!(p.mesh_places().is_empty(), "без человечка модель стоит");
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    for _ in 0..30 {
        p.advance(1.0 / 60.0);
    }
    let idle = p.mesh_places()[0];
    assert_eq!(idle.clip, Some(clip("Idle")));
    assert!(Vec3::from(idle.at).length() < 0.05, "у ног: {:?}", idle.at);
    // Идёт к +X: лицом туда, анимация ходьбы, её момент растёт с пройденным.
    let mut times = Vec::new();
    for _ in 0..30 {
        // Рисование зовёт `walk` каждый кадр: шаг считается там.
        p.walk([1.0, 0.0, 0.0], false);
        p.advance(1.0 / 60.0);
        times.push(p.mesh_places()[0].time);
    }
    let walk = p.mesh_places()[0];
    assert_eq!(walk.clip, Some(clip("Walk")));
    assert!(walk.at[0] > 0.3, "ушёл: {:?}", walk.at);
    assert!(
        (walk.turn[1] - 90.0).abs() < 5.0,
        "лицом к +X: {:?}",
        walk.turn
    );
    assert!(times[29] != times[10], "шаги идут: {times:?}");
    // Прыжок — Jump.
    for k in 0..10 {
        p.walk([0.0; 3], k == 0);
        p.advance(1.0 / 60.0);
    }
    assert_eq!(p.mesh_places()[0].clip, Some(clip("Jump")));
    // Переход плавный: прошлая анимация ещё видна и гаснет.
    let j = p.mesh_places()[0];
    assert!(j.from.is_some() && j.fade < 1.0);
    for _ in 0..12 {
        p.advance(1.0 / 60.0);
    }
    assert_eq!(p.mesh_places()[0].fade, 0.0, "переход кончился");
    // Удар — Strike, его момент растёт за время удара.
    for _ in 0..60 {
        p.walk([0.0; 3], false);
        p.advance(1.0 / 60.0);
    }
    p.strike();
    p.advance(1.0 / 60.0);
    let first = p.mesh_places()[0];
    assert_eq!(first.clip, Some(clip("Strike")));
    p.advance(1.0 / 60.0);
    assert!(p.mesh_places()[0].time > first.time);
    // Удар кончился (врагов в сцене нет) — снова стоит, и можно бить ещё раз.
    for _ in 0..30 {
        p.advance(1.0 / 60.0);
    }
    assert_eq!(p.mesh_places()[0].clip, Some(clip("Idle")));
    p.strike();
    p.advance(1.0 / 60.0);
    assert_eq!(p.mesh_places()[0].clip, Some(clip("Strike")), "второй удар");
    // В кадре модель там, где герой, а не в (5, 0, 5).
    let mut s = s;
    s.set_mesh_places(&p.mesh_places());
    let frame = s.frame(0.0);
    let x = frame
        .meshes
        .iter()
        .flat_map(|m| m.triangles.iter().flatten())
        .map(|v| v.x);
    assert!(x.fold(f32::MIN, f32::max) < 2.0);
    // Чужая анимация — ошибка сцены со списком.
    let e = SpaceScene::parse_in(
        r#"(format: "reyvec-space", version: 1, hero: (model: (mesh: "страж", walk: "Бег")),
        meshes: [(name: "страж", mesh: Model(file: "strazh.glb"))])"#,
        Some(&dir),
    )
    .unwrap_err();
    assert!(e.contains("Бег") && e.contains("Walk"), "{e}");
}

/// Жн.26: враг идёт к герою в обход ящика по сетке навигации и встаёт рядом;
/// дозорный обходит свои точки.
#[test]
fn npc_walks_around_the_crate_to_the_hero_and_the_guard_patrols() {
    let s = scene(
        r#"(name: "ящик", material: "м", at: (0.0, 0.5, 0.0), shape: Box(size: (3.0, 1.0, 1.0))),
        (name: "враг", material: "м", at: (0.0, 0.0, -3.0), shape: Box(size: (0.4, 1.6, 0.4)), npc: (act: Follow, speed: 1.6, keep: 1.0, sees: 12.0)),
        (name: "дозорный", material: "м", at: (6.0, 0.0, -3.0), shape: Box(size: (0.4, 1.6, 0.4)), npc: (act: Patrol, points: [(6.0, 0.0, -3.0), (6.0, 0.0, 3.0)]))"#,
    );
    let mut p = SpacePhysics::build(&s).unwrap();
    p.start_walk([0.0, EYE_HEIGHT, 3.0]);
    let mut widest = 0.0f32;
    let mut guard_far = 0.0f32;
    for _ in 0..(8.0 * 60.0) as usize {
        p.walk([0.0; 3], false);
        p.advance(1.0 / 60.0);
        let e = p.npc_feet(2).unwrap();
        widest = widest.max(e[0].abs());
        guard_far = guard_far.max(p.npc_feet(3).unwrap()[2]);
    }
    let nav = p.nav().expect("сетка построена");
    assert!(!nav.open(Vec3::new(1.4, 0.0, 0.0)), "у края ящика закрыто");
    assert!(nav.open(Vec3::new(3.0, 0.0, 0.0)), "сбоку открыто");
    let e = p.npc_feet(2).unwrap();
    let d = Vec3::new(e[0], 0.0, e[2] - 3.0).length();
    assert!(d < 1.6, "враг рядом с героем: {e:?}");
    assert!(widest > 1.6, "обошёл ящик сбоку: {widest}");
    // Предмет врага едет за ним.
    let place = p.places().into_iter().find(|q| q.object == 2).unwrap();
    assert!((Vec3::from(place.at) - Vec3::from(e)).length() < 1e-3);
    assert!(
        guard_far > 2.5,
        "дозорный дошёл до дальней точки: {guard_far}"
    );
}

/// Жн.26: враг с `climb` идёт к герою на высоком ящике — влезает на уступ, а по
/// лестнице-предмету — на площадку; враг без `climb` остаётся внизу.
#[test]
fn climbing_enemy_reaches_the_hero_on_a_ledge_and_up_a_ladder() {
    let run = |climb: f32, ladder: bool| {
        let extra = if ladder {
            r#"(name: "площадка", material: "м", at: (0.0, 1.25, 3.0), shape: Box(size: (3.0, 2.5, 2.0))),
            (name: "лестница", material: "м", tags: ["лестница"], at: (0.0, 1.25, 1.8), shape: Box(size: (0.8, 2.5, 0.4))),"#
        } else {
            r#"(name: "уступ", material: "м", at: (0.0, 0.5, 3.0), shape: Box(size: (3.0, 1.0, 2.0))),"#
        };
        let s = scene(&format!(
            r#"{extra}
            (name: "враг", material: "м", at: (0.0, 0.0, -2.0), shape: Box(size: (0.4, 1.6, 0.4)), npc: (act: Follow, speed: 1.6, keep: 0.6, sees: 12.0, climb: {climb}))"#
        ));
        let mut p = SpacePhysics::build(&s).unwrap();
        let top = if ladder { 2.5 } else { 1.0 };
        p.start_walk([0.0, top + EYE_HEIGHT + 0.05, 3.3]);
        for _ in 0..(12.0 * 60.0) as usize {
            p.walk([0.0; 3], false);
            p.advance(1.0 / 60.0);
        }
        (p.npc_feet(if ladder { 3 } else { 2 }).unwrap(), top)
    };
    let (low, _) = run(0.0, false);
    assert!(low[1] < 0.2, "не лазает — внизу: {low:?}");
    let (up, top) = run(1.2, false);
    assert!(up[1] > top - 0.1, "влез на уступ: {up:?}");
    let (up, top) = run(1.2, true);
    assert!(up[1] > top - 0.1, "поднялся по лестнице: {up:?}");
}

/// Жн.16 в 3D: удар героя по врагу перед ним отбрасывает и ранит, второй удар
/// убирает врага (сигнал `Broken`); враг сзади не задет.
#[test]
fn hero_strike_knocks_back_and_defeats_the_enemy_in_front() {
    let s = scene(
        r#"(name: "слизень", material: "м", at: (0.0, 0.0, 1.2), shape: Sphere(radius: 0.3), npc: (act: Follow, speed: 0.0, sees: 0.0, health: 2)),
        (name: "сзади", material: "м", at: (0.0, 0.0, -1.2), shape: Sphere(radius: 0.3), npc: (act: Follow, speed: 0.0, sees: 0.0, health: 2))"#,
    );
    let mut p = SpacePhysics::build(&s).unwrap();
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    // Шаг вперёд (+Z): герой смотрит на слизня.
    p.walk([0.0, 0.0, 0.5], false);
    for _ in 0..6 {
        p.advance(1.0 / 60.0);
    }
    p.walk([0.0; 3], false);
    for _ in 0..30 {
        p.advance(1.0 / 60.0);
    }
    let before = p.npc_feet(1).unwrap();
    assert_eq!(p.strike(), 1, "задет только тот, что впереди");
    assert_eq!(p.strike(), 0, "пока идёт удар, новый не начинается");
    for _ in 0..30 {
        p.advance(1.0 / 60.0);
    }
    let after = p.npc_feet(1).unwrap();
    assert!(
        after[2] - before[2] > 0.5,
        "отлетел: {before:?} → {after:?}"
    );
    let events = p.take_events();
    assert!(
        events
            .iter()
            .any(|e| e.name == "слизень" && e.signal == reyvec_frame::Signal::Touched)
    );
    // Подойти и добить.
    p.walk([0.0, 0.0, 1.0], false);
    for _ in 0..40 {
        p.advance(1.0 / 60.0);
    }
    p.walk([0.0; 3], false);
    for _ in 0..30 {
        p.advance(1.0 / 60.0);
    }
    assert_eq!(p.strike(), 1);
    assert!(p.npc_feet(1).is_none(), "побеждённый ушёл");
    assert!(p.hidden().contains(&1), "и пропал с экрана");
    assert!(
        p.take_events()
            .iter()
            .any(|e| e.name == "слизень" && e.signal == reyvec_frame::Signal::Broken)
    );
    assert!(p.npc_feet(2).is_some(), "задний цел");
}

/// Жн.16 в 3D: враг вплотную бьёт героя раз в секунду; здоровье кончилось — герой снова
/// в начале с полным здоровьем.
#[test]
fn enemy_hurts_the_hero_and_the_hero_starts_again() {
    let mut s = scene(
        r#"(name: "слизень", material: "м", at: (0.0, 0.0, 0.8), shape: Sphere(radius: 0.3), npc: (act: Follow, speed: 0.0, keep: 0.6, damage: 1))"#,
    );
    s.hero = Some(reyvec_space::Hero3Entry {
        at: [0.0, 0.0, 0.0],
        health: 2,
        ..Default::default()
    });
    let mut p = SpacePhysics::build(&s).unwrap();
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    assert_eq!(p.hero_health(), Some((2, 2)));
    p.advance(1.0 / 60.0);
    assert_eq!(p.hero_health(), Some((1, 2)), "первый удар");
    for _ in 0..30 {
        p.advance(1.0 / 60.0);
    }
    assert_eq!(p.hero_health(), Some((1, 2)), "секунду не бьют");
    // Слизень рядом: через секунду второй удар, здоровье кончилось — герой в начале.
    for _ in 0..40 {
        p.advance(1.0 / 60.0);
    }
    let events = p.take_events();
    assert!(
        events
            .iter()
            .any(|e| e.name == "герой" && e.signal == reyvec_frame::Signal::Broken),
        "{events:?}"
    );
    assert_eq!(p.hero_health(), Some((2, 2)), "снова полное");
}

/// Жн.5 в 3D: «Место» видно рядом с героем; E даёт сигнал `Used` и надпись, `once` —
/// только раз.
#[test]
fn hero_uses_a_spot_nearby_once() {
    let s = scene(
        r#"(name: "сундук", material: "м", at: (0.0, 0.3, 1.0), shape: Box(size: (0.6, 0.6, 0.6)), spot: (say: "открыть сундук", look: "Внутри ключ", once: true, item: "klyuch")),
        (name: "камень", material: "м", at: (6.0, 0.3, 0.0), shape: Box(size: (0.6, 0.6, 0.6)), spot: ())"#,
    );
    let mut p = SpacePhysics::build(&s).unwrap();
    assert_eq!(p.near_spot(), None, "героя нет");
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    p.advance(1.0 / 60.0);
    assert_eq!(p.near_spot().as_deref(), Some("открыть сундук"));
    assert_eq!(p.use_spot(), Some(("сундук".into(), "Внутри ключ".into())));
    assert!(
        p.take_events()
            .iter()
            .any(|e| e.name == "сундук" && e.signal == reyvec_frame::Signal::Used)
    );
    assert_eq!(p.near_spot(), None, "один раз");
    assert_eq!(p.use_spot(), None);
    // Вещь из «Места» — в памяти игры (своей: скриптов в сцене нет).
    assert_eq!(
        reyvec_script::lock_progress(&p.memory()).number("item.klyuch"),
        1.0
    );
}

/// Жн.27: провода в 3D идут и от «Места» (`Used`), и от врага (`Broken`); показать и
/// спрятать можно любой предмет.
#[test]
fn spot_and_enemy_wires_hide_and_show_objects() {
    let s = scene(
        r#"(name: "рычаг", material: "м", at: (1.0, 0.3, 0.0), shape: Box(size: (0.3, 0.6, 0.3)), spot: (say: "дёрнуть"), wires: [(on: Used, to: "стена", do: Hide)]),
        (name: "слизень", material: "м", at: (0.0, 0.0, 1.2), shape: Sphere(radius: 0.3), npc: (act: Follow, speed: 0.0, sees: 0.0, health: 1), wires: [(on: Broken, to: "стена", do: Show)]),
        (name: "стена", material: "м", at: (5.0, 1.0, 5.0), shape: Box(size: (2.0, 2.0, 0.2)))"#,
    );
    let mut p = SpacePhysics::build(&s).unwrap();
    // Номера в файле: 0 — пол сцены теста.
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    p.walk([0.0, 0.0, 0.5], false);
    for _ in 0..6 {
        p.advance(1.0 / 60.0);
    }
    p.walk([0.0; 3], false);
    for _ in 0..30 {
        p.advance(1.0 / 60.0);
    }
    assert!(!p.is_hidden(3));
    assert_eq!(p.near_spot().as_deref(), Some("дёрнуть"));
    assert!(p.use_spot().is_some());
    assert!(p.is_hidden(3), "«Место» спрятало стену");
    assert_eq!(p.strike(), 1);
    assert!(p.is_hidden(2), "слизень разбит");
    assert!(!p.is_hidden(3), "разбитый враг показал стену");
}

/// Жн.17 в 3D: герой вошёл в арену — встают двери, выходят волны; все разбиты — двери
/// пропадают, видны награды; `pick` — взял одну, вторая пропала.
#[test]
fn arena_waves_doors_and_one_reward() {
    let s = scene(
        r#"(name: "арена", material: "м", at: (0.0, 0.0, 0.0), shape: Box(size: (0.1, 0.1, 0.1)),
            arena: (size: (6.0, 3.0, 6.0), waves: [["слизень 1"], ["слизень 2"]], doors: ["дверь"], reward: ["меч", "щит"], pick: true)),
        (name: "слизень 1", material: "м", at: (0.0, 0.0, 1.2), shape: Sphere(radius: 0.3), npc: (act: Follow, speed: 0.0, sees: 0.0, health: 1)),
        (name: "слизень 2", material: "м", at: (0.0, 0.0, 1.2), shape: Sphere(radius: 0.3), npc: (act: Follow, speed: 0.0, sees: 0.0, health: 1)),
        (name: "дверь", material: "м", at: (0.0, 1.0, -3.0), shape: Box(size: (2.0, 2.0, 0.2))),
        (name: "меч", material: "м", at: (0.8, 0.2, 0.0), shape: Box(size: (0.2, 0.2, 0.2)), spot: (say: "взять меч")),
        (name: "щит", material: "м", at: (-0.8, 0.2, 0.0), shape: Box(size: (0.2, 0.2, 0.2)), spot: (say: "взять щит"))"#,
    );
    // Номера в файле: 0 — пол сцены теста.
    let (s1, s2, door, sword, shield) = (2, 3, 4, 5, 6);
    let mut p = SpacePhysics::build(&s).unwrap();
    let wait = |p: &mut SpacePhysics, n: usize| {
        for _ in 0..n {
            p.advance(1.0 / 60.0);
        }
    };
    wait(&mut p, 5);
    assert!(p.is_hidden(door) && p.is_hidden(sword) && p.is_hidden(s1) && p.is_hidden(s2));
    assert_eq!(p.npc_feet(s1), None, "враг спит без человечка");
    // Герой входит и смотрит на +Z.
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    p.walk([0.0, 0.0, 0.5], false);
    wait(&mut p, 6);
    p.walk([0.0; 3], false);
    wait(&mut p, 30);
    assert!(!p.is_hidden(door), "дверь встала");
    assert!(!p.is_hidden(s1) && p.is_hidden(s2), "вышла первая волна");
    assert_eq!(p.near_spot(), None, "награды ещё не видны");
    assert_eq!(p.strike(), 1);
    wait(&mut p, 40);
    assert!(!p.is_hidden(s2), "вторая волна");
    assert_eq!(p.strike(), 1);
    wait(&mut p, 5);
    assert!(p.is_hidden(door), "победа: двери нет");
    assert!(!p.is_hidden(sword) && !p.is_hidden(shield), "награды видны");
    assert!(p.use_spot().is_some());
    assert_eq!(
        (p.is_hidden(sword), p.is_hidden(shield)),
        (true, true),
        "взял одну — обе пропали из мира"
    );
}

/// Ур.13б: часть уровня с подгрузкой есть в игре, только пока человечек рядом. Ушёл —
/// её предметы и лампа не рисуются и не сталкиваются, ящик стоит, где был; вернулся —
/// всё на месте.
#[test]
fn far_level_parts_leave_the_game_and_come_back() {
    let dir = std::env::temp_dir().join(format!("reyvec-stream-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lager.rspace"),
        r#"(format: "reyvec-space", version: 1,
            materials: [(name: "дерево", color: (0.5, 0.3, 0.2))],
            lamps: [(at: (0.0, 2.0, 0.0), color: (1.0, 0.8, 0.6), power: 2.0, range: 6.0, bulb: 0.1)],
            objects: [
                (name: "стена", material: "дерево", at: (0.0, 1.0, -2.0), shape: Box(size: (4.0, 2.0, 0.2))),
                (name: "ящик", material: "дерево", at: (1.0, 0.25, 0.0), shape: Box(size: (0.5, 0.5, 0.5)), body: ()),
            ])"#,
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        parts: [(file: "lager.rspace", at: (40.0, 0.0, 0.0), stream: 15.0)],
        objects: [(name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0))])"#;
    let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    assert_eq!(s.streams().len(), 1);
    assert_eq!(s.streams()[0].objects, 1..3, "стена и ящик части");
    let wall = 1;
    let box_ = 2;
    let bulb = s.bulb_shapes()[0].expect("у лампы шарик");
    let mut p = SpacePhysics::build(&s).unwrap();
    // Без человечка все части в игре.
    assert!(!p.stream_parts());
    assert!(p.hidden().is_empty() && p.hidden_lamps().is_empty());
    // Человечек у начала уровня — часть в 40 м, дальше 15: уходит из игры.
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    run(&mut p, 0.5);
    let box_at = |p: &SpacePhysics| {
        let k = p.bodies.iter().position(|&(o, _)| o == box_).unwrap();
        p.places()[k].at
    };
    let before = box_at(&p);
    assert!(p.stream_parts(), "часть ушла");
    let hidden = p.hidden();
    assert!(hidden.contains(&wall) && hidden.contains(&box_) && hidden.contains(&bulb));
    assert_eq!(p.hidden_lamps(), vec![0]);
    assert!(!p.is_near(wall));
    // Луч сквозь место стены её не встречает: стены нет в мире столкновений.
    run(&mut p, 0.1);
    let through = p.world.cast_ray([40.0, 1.0, 5.0], [0.0, 0.0, -1.0], 20.0);
    assert!(
        through.is_none_or(|(_, d)| d > 7.5),
        "стена убрана: {through:?}"
    );
    run(&mut p, 1.0);
    assert_eq!(box_at(&p), before, "ящик ждёт на месте");
    // Человечек подошёл к лагерю: часть снова в игре, стена держит луч.
    p.start_walk([35.0, EYE_HEIGHT, 0.0]);
    run(&mut p, 0.2);
    assert!(p.stream_parts(), "часть вернулась");
    assert!(p.hidden().is_empty() && p.hidden_lamps().is_empty());
    run(&mut p, 0.1);
    let (_, d) = p
        .world
        .cast_ray([40.0, 1.0, 5.0], [0.0, 0.0, -1.0], 20.0)
        .expect("стена на месте");
    assert!((d - 6.9).abs() < 0.05, "до стены: {d}");
    // На краю радиуса часть не мигает: в 17 м (радиус 15 с запасом) ещё в игре.
    p.start_walk([23.0, EYE_HEIGHT, 0.0]);
    run(&mut p, 0.2);
    assert!(!p.stream_parts());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Кб.2: склад из блоков — человечек поднимается по маршу на второй этаж и по второму
/// маршу на крышу. Физика видит слитые коробки и пандусы, а не сотни деталей.
#[test]
fn walker_climbs_block_stairs_to_the_roof() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = include_str!("../../../scenes/3d/blocks.rspace");
    let s = SpaceScene::parse_in(text, Some(dir)).unwrap();
    let mut p = SpacePhysics::build(&s).unwrap();
    let ghosts = s.objects().iter().filter(|o| o.ghost).count();
    assert!(
        p.fixed < ghosts / 2,
        "{} тел столкновений на {ghosts} деталей",
        p.fixed
    );
    // У нижней ступени первого марша, на полу первого этажа.
    p.start_walk([0.0, 0.1 + EYE_HEIGHT, 3.0]);
    walk_to(&mut p, [0.0, -2.2], 6.0);
    let (eye, _) = p.walker_eye().unwrap();
    assert!(
        (eye[1] - EYE_HEIGHT - 3.1).abs() < 0.1 && eye[2] < -1.7,
        "на втором этаже: {eye:?}"
    );
    // Вокруг дыры к низу второго марша и вверх.
    walk_to(&mut p, [2.0, -2.2], 2.0);
    // Низ марша — у конца стенок-поручней, обходим их с запасом.
    walk_to(&mut p, [2.0, 3.3], 4.0);
    walk_to(&mut p, [3.0, 3.3], 1.5);
    walk_to(&mut p, [3.0, -2.2], 6.0);
    let (eye, _) = p.walker_eye().unwrap();
    assert!(
        (eye[1] - EYE_HEIGHT - 6.1).abs() < 0.1 && eye[2] < -1.7,
        "на крыше: {eye:?}"
    );
}

/// С.9п: модель из файла твёрдая — формами столкновений из файла, коробкой или сеткой;
/// с `solid: None` ящик проходит её насквозь до пола.
#[test]
fn crate_lands_on_a_solid_file_model() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let rest = |file: &str, solid: &str| -> (f32, SpacePhysicsStats) {
        let text = format!(
            r#"(format: "reyvec-space", version: 1,
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [
                (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                (name: "ящик", material: "м", at: (-0.5, 2.5, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
            ],
            meshes: [(name: "станок", mesh: Model(file: "models/{file}"){solid})],
        )"#
        );
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        run(&mut p, 2.5);
        (p.places()[0].at[1], p.stats())
    };
    // Корпус станка — до высоты 1.0; половина ящика 0.15.
    let (y, st) = rest("machine-lod.glb", "");
    assert!((y - 1.15).abs() < 0.05, "формы из файла: {y}");
    assert_eq!(st.fixed, 1 + 6);
    let (y, _) = rest("machine.glb", ", solid: Box");
    assert!(
        (y - 1.65).abs() < 0.05,
        "коробка по краям, до верха дымохода: {y}"
    );
    let (y, st) = rest("machine.glb", ", solid: Mesh");
    assert!((y - 1.15).abs() < 0.05, "сеткой: {y}");
    assert_eq!(st.meshes, 1);
    let (y, _) = rest("machine-lod.glb", ", solid: None");
    assert!((y - 0.15).abs() < 0.05, "насквозь до пола: {y}");
    let (y, _) = rest("machine.glb", "");
    assert!(
        (y - 0.15).abs() < 0.05,
        "без форм в файле — не твёрдая: {y}"
    );
}

/// Сцена «Модели: твёрдые и дальние» (С.9п): ящики ложатся на станки, а не падают сквозь.
#[test]
fn models_far_scene_crates_rest_on_machines() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("models-far.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    assert!(s.notes.is_empty(), "{:?}", s.notes);
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    run(&mut p, 3.0);
    let heights: Vec<f32> = p.places().iter().map(|pl| pl.at[1]).collect();
    // Корпус станка — до 1.0; коробка второго — до верха дымохода (1.5).
    assert!(heights[0] > 1.0 && heights[1] > 1.0, "{heights:?}");
    assert!((heights[2] - 1.65).abs() < 0.05, "{heights:?}");
}

/// Кб.8: скрипт ставит и убирает блоки — твёрдые тела сетки перестраиваются в потоке
/// физики, рисованию уходят правки, и у него сетка раскладывается так же.
#[test]
fn scripts_place_and_remove_blocks() {
    let dir = std::env::temp_dir().join(format!("reyvec-blocks8-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("stroi.luau"),
        "local done = false\nlocal t = 0\nfunction update(me, hero, dt)\n  t = t + dt\n  if t > 0.3 and not done then\n    scene.place(\"стена\", 1.5, 0.5, 0.5)\n    scene.remove(3.5, 0.5, 1.5)\n    done = true\n  end\nend\n",
    )
    .unwrap();
    let kit = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenes/3d/наборы/бетонный-склад.rkit"
    )
    // На Windows в пути обратные черты: в строке RON это начало escape.
    .replace('\\', "/");
    let text = format!(
        r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "строитель", material: "м", at: (0.0, 6.0, 0.0),
             shape: Sphere(radius: 0.2), script: "stroi.luau"),
            (name: "мяч", material: "м", at: (30.0, 3.0, 0.0), shape: Sphere(radius: 0.3),
             body: ()),
        ],
        blocks: [(kit: "{kit}", floors: [(level: 0, rows: ["....", "...."])])])"#
    );
    let s = SpaceScene::parse_in(&text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::build(&s).unwrap();
    let top = |p: &SpacePhysics, x: f32, z: f32| {
        p.world()
            .cast_ray([x, 10.0, z], [0.0, -1.0, 0.0], 20.0)
            .map(|(_, t)| 10.0 - t)
    };
    run(&mut p, 0.1);
    assert!(p.take_block_edits().is_empty());
    let slab = top(&p, 3.5, 1.5).expect("плита пола");
    assert!(slab < 0.5, "{slab}");
    assert!(top(&p, 1.5, 0.5).unwrap() < 0.5);
    run(&mut p, 0.4);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let edits = p.take_block_edits();
    assert_eq!(edits.len(), 2, "{edits:?}");
    // Стена встала (столб выше человека), убранной плиты нет.
    assert!(top(&p, 1.5, 0.5).unwrap() > 3.0, "{:?}", top(&p, 1.5, 0.5));
    assert!(
        top(&p, 3.5, 1.5).is_none_or(|h| h < -1.0),
        "{:?}",
        top(&p, 3.5, 1.5)
    );
    // Рисование повторяет правки: номера предметов до сеток те же, деталь стены есть,
    // плиты в убранной клетке нет.
    let mut r = s.clone();
    for e in &edits {
        assert_eq!(r.edit_blocks(e), Ok(true));
    }
    assert_eq!(r.objects()[..2], s.objects()[..2]);
    let names: Vec<&str> = r.objects().iter().map(|o| o.name.as_str()).collect();
    assert!(
        names
            .iter()
            .any(|n| n.starts_with("блоки: стена-") && n.ends_with(" 1·0·0")),
        "{names:?}"
    );
    assert!(!names.iter().any(|n| n.ends_with(" 3·0·1")), "{names:?}");
    // Та же правка ещё раз ничего не меняет; метки, которой нет в наборе, — ошибка.
    assert_eq!(r.edit_blocks(&edits[0]), Ok(false));
    let bad = reyvec_space::block_world::BlockEdit {
        at: [0.5, 0.5, 0.5],
        label: Some("пушка".into()),
    };
    assert!(r.edit_blocks(&bad).unwrap_err().contains("пушка"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Кб.8 в складе: садовник через 3 с растит газон по клетке за 1,5 с, рисование
/// повторяет правки — бордюр обходит новую клетку.
#[test]
fn gardener_grows_the_warehouse_lawn() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = include_str!("../../../scenes/3d/blocks.rspace");
    let s = SpaceScene::parse_in(text, Some(dir)).unwrap();
    let mut p = SpacePhysics::build(&s).unwrap();
    run(&mut p, 2.9);
    assert!(
        p.take_block_edits().is_empty(),
        "первые 3 секунды газон как в файле"
    );
    run(&mut p, 1.7);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let edits = p.take_block_edits();
    assert_eq!(edits.len(), 2, "{edits:?}");
    let mut r = s.clone();
    for e in &edits {
        assert_eq!(r.edit_blocks(e), Ok(true));
    }
    let count = |sc: &SpaceScene, p: &str| {
        sc.objects()
            .iter()
            .filter(|o| o.name.starts_with(p))
            .count()
    };
    assert!(count(&r, "блоки: газон-") > count(&s, "блоки: газон-"));
    assert_eq!(count(&r, "блоки: нет правила"), 0);
}

/// Сс.4: шкаф с `states` в «Лесной башне» — каждое E у шкафа показывает его в
/// следующем состоянии, после последнего снова закрытый.
#[test]
fn a_spot_with_states_cycles_the_cabinet() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo/scenes/vitrina");
    let text = std::fs::read_to_string(dir.join("bashnya-1.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::build(&s).unwrap();
    let find = |n: &str| s.objects().iter().position(|o| o.name == n).unwrap();
    let order = [
        find("шкаф"),
        find("шкаф · открыт"),
        find("шкаф · пустой"),
        find("шкаф · заполненный"),
    ];
    let shown = |p: &SpacePhysics| {
        order
            .iter()
            .filter(|&&o| !p.is_hidden(o))
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&p), vec![order[0]], "сначала только закрытый");
    p.start_walk([-1.6, EYE_HEIGHT, 5.9]);
    p.advance(1.0 / 60.0);
    for k in 1..=4 {
        assert_eq!(p.near_spot().as_deref(), Some("открыть шкаф"), "шаг {k}");
        assert!(p.use_spot().is_some());
        for _ in 0..3 {
            p.advance(1.0 / 60.0);
        }
        assert_eq!(shown(&p), vec![order[k % 4]], "шаг {k}");
    }
}

/// Мт.8/9 на ходу: скрипт стреляет лучом и ставит дырку и пятно в точку попадания;
/// рисование кладёт их на предмет (в его оси, предмет повёрнут): в точке попадания
/// выемка, пятно и дырка на одной детали — одна новая копия материала.
#[test]
fn script_shot_leaves_a_hole_and_blood() {
    let dir = std::env::temp_dir().join(format!("reyvec-shot3-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("shot.luau"),
        "local done = false\nfunction update(me, hero, dt)\n  if done then return end\n  local h = scene.ray(0.2, 1.0, -3, 0, 0, 1, 10)\n  if h then\n    done = true\n    scene.hole(h, h.x, h.y, h.z, 0.04)\n    scene.stain(h, h.x, h.y + 0.05, h.z, 0.1, \"blood\")\n  end\nend\n",
    )
    .unwrap();
    let text = r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5)),
                    (name: "сосна", color: (0.6, 0.4, 0.2), solid: (matter: "pine"))],
        objects: [
            (name: "стрелок", material: "м", at: (0.0, 3.0, -3.0),
             shape: Sphere(radius: 0.1), script: "shot.luau"),
            (name: "доска", material: "сосна", at: (0.0, 1.0, 0.0), turn: (0.0, 90.0, 0.0),
             shape: Box(size: (0.1, 1.0, 1.2))),
            (name: "мяч", material: "м", at: (30.0, 3.0, 0.0), shape: Sphere(radius: 0.3),
             body: ()),
        ])"#;
    let mut s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::build(&s).unwrap();
    run(&mut p, 0.1);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let marks = p.take_marks();
    assert_eq!(marks.len(), 2, "{marks:?}");
    assert_eq!(marks[0].object, 1);
    // Доска повёрнута на 90° вокруг y: толщина 0,1 м — вдоль z, лицо на z = −0,05.
    assert!((marks[0].at[2] + 0.05).abs() < 0.01, "{:?}", marks[0].at);
    let materials = s.materials.len();
    let inside = glam::Vec3::new(0.2, 1.0, -0.04);
    let program = |s: &SpaceScene| reyvec_sdf::shape3d::compile(&s.frame(0.0).shapes[1]).unwrap();
    assert!(
        program(&s).distance(inside).0 < 0.0,
        "до выстрела — внутри доски"
    );
    for m in &marks {
        s.mark(m, 0.0, &[]).unwrap();
    }
    assert!(program(&s).distance(inside).0 > 0.0, "в выемке — пусто");
    assert_eq!(s.materials.len(), materials + 1, "одна копия на деталь");
    let solid = s.materials[materials].solid.unwrap();
    assert_eq!(solid.stain_count, 2, "подпалина дырки и кровь");
    assert_eq!(solid.cut, reyvec_sdf::solid_material::SolidFace::Broken);
    // Много выстрелов: копия та же, старые пятна уходят, выемок не больше предела.
    for k in 0..40 {
        let mut m = marks[0];
        m.at[0] = 0.2 + 0.01 * k as f32;
        s.mark(&m, 0.0, &[]).unwrap();
    }
    assert_eq!(s.materials.len(), materials + 1);
    assert_eq!(s.materials[materials].solid.unwrap().stain_count, 8);
    let mut bad = marks[0];
    bad.object = 99;
    assert!(s.mark(&bad, 0.0, &[]).unwrap_err().contains("99"));
}

/// Сцена «тир» (`scenes/3d/tir.rspace`): ствол за 4 с делает 36 выстрелов, следы
/// ложатся на мишени без ошибок.
#[test]
fn tir_scene_shoots_marks() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/tir.rspace");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut s = SpaceScene::parse_in(&text, path.parent()).unwrap();
    let mut p = SpacePhysics::build(&s).unwrap();
    run(&mut p, 4.0);
    assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    let marks = p.take_marks();
    let holes = marks
        .iter()
        .filter(|m| matches!(m.kind, reyvec_space::MarkKind::Hole { .. }))
        .count();
    // Первый выстрел бывает раньше, чем мир столкновений собран: мимо.
    assert!(holes >= 34, "{holes}: {marks:?}");
    assert!(marks.len() - holes >= 7, "{marks:?}");
    let targets: std::collections::BTreeSet<usize> = marks.iter().map(|m| m.object).collect();
    assert_eq!(targets.into_iter().collect::<Vec<_>>(), [1, 2, 3]);
    let before = s.materials.len();
    for m in &marks {
        s.mark(m, 4.0, &[]).unwrap();
    }
    assert!(s.materials.len() > before && s.materials.len() <= before + 3);
}

/// Сцена «Фабрика»: скала из генератора (кирпичи без картинки на видеокарте) получает
/// сетку столкновений, ящик ложится на неё, а не проваливается и не роняет загрузку.
#[test]
fn crate_lands_on_a_generated_cliff() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = r#"(format: "reyvec-space", version: 1,
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [
            (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "скала", material: "м", shape: Use(model: "фабрика/столб-гранит")),
            (name: "ящик", material: "м", at: (0.0, 12.0, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
        ])"#;
    let s = SpaceScene::parse_in(text, Some(dir)).unwrap();
    let mut p = SpacePhysics::new(&s).unwrap().unwrap();
    assert_eq!(p.stats().meshes, 1, "у скалы сетка столкновений");
    run(&mut p, 3.0);
    let at = p.places()[0].at;
    assert!(at[1] > 1.0, "ящик провалился сквозь скалу: {at:?}");
}

/// Зоны объёма: вошёл — `Entered` и провод показывает лампу, вышел — `Left`; флажок
/// меняет место после падения; ловушка у героя без здоровья — сразу на флажок;
/// финиш — событие «уровень пройден».
#[test]
fn zones_signal_checkpoint_trap_and_finish() {
    let s = scene(
        r#"(name: "зона", material: "м", at: (2.0, 1.0, 0.0), shape: Move(at: (0.0, 3.0, 0.0), shape: Sphere(radius: 0.05)),
               zone: (size: (1.0, 2.0, 1.0)), wires: [(on: Entered, to: "лампа", do: Show), (on: Left, to: "лампа", do: Hide)]),
           (name: "лампа", material: "м", at: (2.0, 3.0, 3.0), shape: Box(size: (0.1, 0.1, 0.1))),
           (name: "флажок", material: "м", at: (4.0, 1.0, 0.0), shape: Move(at: (0.0, 3.0, 0.0), shape: Sphere(radius: 0.05)),
               zone: (size: (1.0, 2.0, 1.0), checkpoint: true)),
           (name: "шипы", material: "м", at: (6.0, 1.0, 0.0), shape: Move(at: (0.0, 3.0, 0.0), shape: Sphere(radius: 0.05)),
               zone: (size: (1.0, 2.0, 1.0), damage: 1)),
           (name: "финиш", material: "м", at: (4.0, 1.0, 3.0), shape: Move(at: (0.0, 3.0, 0.0), shape: Sphere(radius: 0.05)),
               zone: (size: (1.0, 2.0, 1.0), finish: true))"#,
    );
    let mut p = SpacePhysics::build(&s).unwrap();
    p.start_walk([0.0, EYE_HEIGHT, 0.0]);
    let names = |p: &mut SpacePhysics| -> Vec<(String, Signal)> {
        p.take_events()
            .into_iter()
            .map(|e| (e.name, e.signal))
            .collect()
    };
    walk_to(&mut p, [2.0, 0.0], 2.0);
    let e = names(&mut p);
    assert!(e.contains(&("зона".into(), Signal::Entered)), "{e:?}");
    walk_to(&mut p, [4.0, 0.0], 2.0);
    let e = names(&mut p);
    assert!(e.contains(&("зона".into(), Signal::Left)), "{e:?}");
    assert!(e.contains(&("флажок".into(), Signal::Reached)), "{e:?}");
    // Шипы: героя без здоровья сразу возвращает на флажок.
    walk_to(&mut p, [6.0, 0.0], 2.0);
    let e = names(&mut p);
    assert!(e.contains(&(HERO_NAME.into(), Signal::Broken)), "{e:?}");
    assert_eq!(
        [p.hero_home[0], p.hero_home[2]],
        [4.0, 0.0],
        "встаёт посреди флажка"
    );
    // Сразу после шипов герой стоит на флажке.
    let mut p2 = SpacePhysics::build(&s).unwrap();
    p2.start_walk([4.0, EYE_HEIGHT, 0.0]);
    run(&mut p2, 0.2);
    p2.take_events();
    let mut back = None;
    for _ in 0..240 {
        p2.walk([1.6, 0.0, 0.0], false);
        p2.advance(1.0 / 60.0);
        if p2.take_events().iter().any(|e| e.name == HERO_NAME) {
            back = p2.walker_eye();
            break;
        }
    }
    let (eye, _) = back.expect("шипы вернули героя");
    assert!(
        (eye[0] - 4.0).abs() < 0.1 && eye[2].abs() < 0.1,
        "на флажке: {eye:?}"
    );
    walk_to(&mut p, [4.0, 3.0], 2.0);
    let e = names(&mut p);
    assert!(e.contains(&(LEVEL_DONE.into(), Signal::Entered)), "{e:?}");
}

#[test]
fn zone_needs_a_size_and_reached_needs_a_checkpoint() {
    let bad = |objects: &str| {
        let text = format!(
            r#"(format: "reyvec-space", version: 1, materials: [(name: "м", color: (0.5, 0.5, 0.5))],
                objects: [{objects}])"#
        );
        SpaceScene::parse(&text).unwrap_err()
    };
    let e = bad(
        r#"(name: "з", material: "м", shape: Sphere(radius: 0.1), zone: (size: (0.0, 1.0, 1.0)))"#,
    );
    assert!(e.to_string().contains("zone: size"), "{e}");
    let e = bad(
        r#"(name: "з", material: "м", shape: Sphere(radius: 0.1), zone: (), wires: [(on: Reached, to: "з", do: Hide)])"#,
    );
    assert!(e.to_string().contains("checkpoint"), "{e}");
}

/// Пример `scenes/3d/zones.rspace` читается, и в нём четыре зоны.
#[test]
fn zones_example_reads() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let text = std::fs::read_to_string(dir.join("zones.rspace")).unwrap();
    let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
    let p = SpacePhysics::build(&s).unwrap();
    assert_eq!(p.zones.len(), 4);
}
