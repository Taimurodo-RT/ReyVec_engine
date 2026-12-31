//! Проверки полигона физики (6.13): сочленения, мягкие тела, повторы и выброс тел из
//! файла сцены.

use super::*;

fn library() -> ShapeLibrary {
    ShapeLibrary::new(0.001)
}

fn polygon() -> SceneWorld {
    let path = std::path::Path::new(EXAMPLE_DIR).join("physics-polygon.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap()
}

fn place(w: &mut SceneWorld, name: &str) -> Placement {
    let e = w
        .find(name)
        .unwrap_or_else(|| panic!("нет предмета «{name}»"));
    *w.world_mut().get::<Placement>(e).unwrap()
}

/// Прогоняет мир `seconds` секунд шагами логики, начиная с `from`.
fn run(w: &mut SceneWorld, from: f64, seconds: f64) -> f64 {
    let steps = (seconds * 60.0).round() as usize;
    let mut t = from;
    for _ in 0..steps {
        t += 1.0 / 60.0;
        w.update_at(t);
    }
    t
}

#[test]
fn polygon_scene_builds_and_runs() {
    let mut w = polygon();
    let t = run(&mut w, 0.0, 6.0);
    let scene = w.snapshot();
    let stats = scene.physics.expect("в полигоне есть физика");
    eprintln!("{stats:?}, сущностей {}", scene.entities);
    assert!(stats.bodies >= 300, "тел {}", stats.bodies);
    assert!(stats.joints >= 40, "сочленений {}", stats.joints);
    assert!(stats.soft >= 5, "мягких {}", stats.soft);
    // Желе — SDF-объекты, их три; всё в пределах видеокарты.
    assert!(scene.objects.len() <= MAX_OBJECTS);
    assert!(scene.objects.iter().map(|o| o.parts.len()).sum::<usize>() <= MAX_PARTS);
    // Маятник уронил домино: первые десять костяшек лежат одна на другой.
    for i in 1..=10 {
        let d = place(&mut w, &format!("домино {i}"));
        assert!(d.angle < -45.0, "домино {i} стоит: {}", d.angle);
    }
    // Пирамида стоит: верхний кубик почти на месте.
    let top = place(&mut w, "кубик 20.1");
    eprintln!("вершина пирамиды: {:?}", top.at);
    assert!((top.at[0] - (-0.4 + 0.0705 * 9.5)).abs() < 0.05);
    assert!(top.at[1] > -0.745 + 19.0 * 0.0702 - 0.06);
    // Мост висит: средняя доска ниже краёв, но не упала на пол.
    let mid = place(&mut w, "доска 7");
    eprintln!("доска 7: {:?}", mid.at);
    assert!(mid.at[1] < -0.35 && mid.at[1] > -0.6);
    // Машина ездит, кукла висит на верёвке.
    let car = place(&mut w, "машина");
    eprintln!("машина: {:?}", car.at);
    assert!(car.at[1] > -0.75 && car.at[1] < -0.4);
    let doll = place(&mut w, "кукла 1 голова");
    eprintln!("кукла 1: {:?}", doll.at);
    assert!(doll.at[1] > -0.3);
    let t = run(&mut w, t, 10.0);
    let scene = w.snapshot();
    let stats = scene.physics.unwrap();
    eprintln!("через {t:.0} с: {stats:?}");
    // Кубики накопились на полке, и её сварка оторвалась.
    assert!(stats.broken >= 1, "полка не оторвалась");
}

fn small(nodes: &str) -> SceneWorld {
    let text = format!("(format: \"reyvec-scene\", version: 1, nodes: [{nodes}])");
    let file = SceneFile::parse(&text).unwrap();
    SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap()
}

/// Выброшенные тела ложатся на тонкую полку, а не пролетают сквозь неё.
#[test]
fn spawned_bodies_land_on_a_shelf() {
    let mut w = small(
        r##"
        (name: "пол", solids: [(at: (0.0, -0.88), size: (8.0, 0.2))]),
        (name: "полка", at: (0.25, -0.25), body: (size: (0.5, 0.04)),
            shapes: [Rect(at: (0.0, 0.0), size: (0.5, 0.04), color: "#fff")],
            joints: [(kind: Weld, to: World, at: (-0.25, 0.0))]),
        (name: "песок", at: (0.4, 0.55), body: (size: (0.045, 0.045), density: 3.0),
            shapes: [Rect(at: (0.0, 0.0), size: (0.045, 0.045), color: "#fff")],
            spawn: (every: 0.25, life: 30.0, max: 4)),
    "##,
    );
    // Тела вылетают в 0,25, 0,5 и 0,75 с; к 1,2 с первые три лежат на полке.
    run(&mut w, 0.0, 1.2);
    for i in 1..=3 {
        let p = place(&mut w, &format!("песок ~{i}"));
        assert!(
            p.at[1] > -0.25 && p.at[1] < -0.1,
            "песок ~{i} не на полке: {:?}",
            p.at
        );
    }
}

/// Консоль «создать» (тред «режим бога»): тело образца появляется там, где просили, и
/// ложится на полку; чужое имя — понятная ошибка, а не тишина.
#[test]
fn console_spawns_a_sample_where_asked() {
    let mut w = small(
        r##"
        (name: "пол", solids: [(at: (0.0, -0.88), size: (8.0, 0.2))]),
        (name: "полка", at: (-1.0, -0.25), body: (size: (0.5, 0.04)),
            shapes: [Rect(at: (0.0, 0.0), size: (0.5, 0.04), color: "#fff")],
            joints: [(kind: Weld, to: World, at: (-0.25, 0.0))]),
        (name: "песок", at: (0.4, 0.55), body: (size: (0.045, 0.045), density: 3.0),
            shapes: [Rect(at: (0.0, 0.0), size: (0.045, 0.045), color: "#fff")],
            spawn: (every: 100.0, life: 30.0, max: 4)),
    "##,
    );
    assert_eq!(
        w.debug(&crate::DebugCommand::Samples),
        Ok("образцы: песок".to_owned())
    );
    let wrong = crate::DebugCommand::Spawn {
        name: "камень".into(),
        at: [0.0, 0.0],
    };
    assert!(w.debug(&wrong).unwrap_err().contains("камень"));
    let ask = crate::DebugCommand::Spawn {
        name: "песок".into(),
        at: [-1.0, 0.1],
    };
    w.debug(&ask).unwrap();
    run(&mut w, 0.0, 1.0);
    let p = place(&mut w, "песок ~1");
    assert!(
        (p.at[0] + 1.0).abs() < 0.2 && p.at[1] > -0.25 && p.at[1] < -0.1,
        "песок не на полке под точкой: {:?}",
        p.at
    );
}

#[test]
fn joint_to_a_missing_body_is_an_error() {
    let text = r##"(format: "reyvec-scene", version: 1, nodes: [
        (name: "ящик", body: (size: (0.1, 0.1)),
            joints: [(kind: Hinge, to: Node("нет такого"))]),
    ])"##;
    let file = SceneFile::parse(text).unwrap();
    let err = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new())
        .err()
        .expect("ошибка");
    assert!(err.to_string().contains("нет такого"), "{err}");
}

#[test]
fn repeat_makes_named_copies_and_chains_them_with_prev() {
    let mut w = small(
        r##"
        (name: "звено", at: (0.0, 0.5), body: (size: (0.1, 0.02)),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.02), color: "#fff")],
            repeat: (count: 5, step: (0.1, 0.0)),
            joints: [(kind: Hinge, to: Prev, at: (-0.05, 0.0))]),
    "##,
    );
    run(&mut w, 0.0, 2.0);
    let stats = w.snapshot().physics.unwrap();
    assert_eq!(stats.bodies, 5);
    assert_eq!(stats.joints, 5);
    // Цепь висит на первом шарнире: концы звеньев остались вместе.
    let (a, b) = (place(&mut w, "звено 2"), place(&mut w, "звено 3"));
    let gap = ((a.at[0] - b.at[0]).powi(2) + (a.at[1] - b.at[1]).powi(2)).sqrt();
    assert!((gap - 0.1).abs() < 0.01, "звенья разошлись: {gap}");
    assert!(b.at[1] < 0.45, "цепь не провисла: {:?}", b.at);
}

#[test]
fn shapes_of_the_polygon_collide_with_their_real_form() {
    // 9.3: ящик съезжает по дуге холма, герой стоит на вращающейся звезде, а с края
    // скруглённой банки и с капли соскальзывает на пол.
    let mut w = polygon();
    let mut t = run(&mut w, 0.0, 0.2);
    let start = place(&mut w, "ящик на холме").at;
    w.set_player_body(reyvec_game::Body::new([-2.7, 0.1]));
    let mut on_star = 0;
    let star = w.find("звезда").unwrap().to_bits();
    let mut star_ids = std::collections::HashSet::new();
    let (solids, _) = w.colliders();
    for (c, s) in &solids {
        if s.shape.as_polyline().is_some() {
            star_ids.insert(c.id);
        }
    }
    assert!(!star_ids.is_empty(), "звезда — контур, а не прямоугольник");
    for _ in 0..180 {
        t = run(&mut w, t, 1.0 / 60.0);
        let b = w.player_body().unwrap();
        on_star += usize::from(b.on_ground && b.ground().is_some_and(|g| star_ids.contains(&g)));
    }
    let _ = star;
    assert!(on_star > 60, "на звезде шагов: {on_star}");
    // Ящик соскользнул с вершины холма вправо, к подножию.
    let end = place(&mut w, "ящик на холме").at;
    eprintln!("ящик на холме: {start:?} → {end:?}");
    assert!(
        end[0] > start[0] + 0.3,
        "ящик не съехал: {start:?} → {end:?}"
    );
    assert!(end[1] < -0.6, "ящик не внизу: {end:?}");
    // С края банки и с капли герой не стоит внутри: ставим над краем — оказывается на полу.
    for x in [-5.43, -6.18] {
        w.set_player_body(reyvec_game::Body::new([x, -0.2]));
        t = run(&mut w, t, 2.0);
        let b = w.player_body().unwrap();
        let (solids, _) = w.colliders();
        let bb = reyvec_game::Aabb::around(b.pos, [0.07, 0.14]);
        for (_, s) in &solids {
            let mut one = reyvec_game::Space::new();
            one.push(s.clone());
            assert!(
                !one.overlaps(bb, &reyvec_game::Filter::default()),
                "герой внутри {:?} у {x}: {:?}",
                s.shape.shape_type(),
                b.pos
            );
        }
    }
}

#[test]
fn hero_stands_on_the_soft_jelly_and_squashes_it() {
    // 9.4: желе — опора героя. Мягкое желе под ним сминается, но не пропускает до пола.
    let mut w = polygon();
    let mut t = run(&mut w, 0.0, 2.0);
    w.set_player_body(reyvec_game::Body::new([15.1, 0.3]));
    let mut on_soft = 0;
    for _ in 0..180 {
        t = run(&mut w, t, 1.0 / 60.0);
        let b = w.player_body().unwrap();
        on_soft +=
            usize::from(b.on_ground && b.ground().is_some_and(|g| g >= (1 << 62) + (1 << 56)));
    }
    let b = w.player_body().unwrap();
    let feet = b.pos[1] - 0.14;
    eprintln!("герой на желе: {:?}, на мягком шагов {on_soft}", b.pos);
    assert!(on_soft > 120, "на желе шагов: {on_soft}");
    assert!(feet > -0.78 + 0.03, "не провалился до пола: {feet}");
}

#[test]
fn particles_see_figures_bodies_and_soft_bodies() {
    // 9.5: препятствия для частиц — настоящие формы: контур звезды (тонкие отрезки),
    // ящики физики (повёрнутые прямоугольники), желе (капсулы по краю).
    use reyvec_game::ObstacleShape;
    let mut w = polygon();
    run(&mut w, 0.0, 0.5);
    let scene = w.snapshot();
    let lines = scene
        .obstacles
        .iter()
        .filter(|o| matches!(o.shape, ObstacleShape::Capsule { r, .. } if r == 0.0))
        .count();
    let round = scene
        .obstacles
        .iter()
        .filter(|o| matches!(o.shape, ObstacleShape::Capsule { r, .. } if r > 0.0))
        .count();
    let boxes = scene
        .obstacles
        .iter()
        .filter(|o| matches!(o.shape, ObstacleShape::Box { .. }))
        .count();
    eprintln!("линий {lines}, круглых {round}, прямоугольников {boxes}");
    assert!(lines >= 10, "контуры фигур: {lines}");
    assert!(round >= 48, "желе и шары: {round}");
    assert!(boxes >= 200, "ящики и уровень: {boxes}");
    // Вращающаяся звезда движется: у её отрезков есть скорость.
    assert!(
        scene.obstacles.iter().any(|o| o.spin.abs() > 0.1
            && matches!(o.shape, ObstacleShape::Capsule { r, .. } if r == 0.0)),
        "звезда вращается"
    );
}

#[test]
fn crate_pushed_off_the_high_shelf_hurts_the_dummy() {
    // 9.6: на полигоне железный ящик, сброшенный с высокой полки, ранит манекен под ней.
    let mut w = polygon();
    let mut t = run(&mut w, 0.0, 1.0);
    let e = w.find("манекен под полкой").unwrap();
    let hp = w
        .world_mut()
        .get::<crate::world::Target>(e)
        .unwrap()
        .dummy
        .hp;
    // Тянем мышью железный ящик за правый край полки и отпускаем над манекеном.
    let crate_at = place(&mut w, "железный ящик на полке").at;
    let grab = |at: [f64; 2], held: bool| crate::Pointer {
        at,
        held,
        blast: false,
    };
    for i in 0..90 {
        let x = crate_at[0] + 0.3 * (f64::from(i) / 40.0).min(1.0);
        w.set_pointer(grab([x, crate_at[1] + 0.05], true));
        t = run(&mut w, t, 1.0 / 60.0);
    }
    w.set_pointer(grab([crate_at[0] + 0.3, crate_at[1]], false));
    run(&mut w, t, 2.0);
    let left = w
        .world_mut()
        .get::<crate::world::Target>(e)
        .unwrap()
        .dummy
        .hp;
    eprintln!("здоровье манекена {hp} → {left}");
    assert!(left < hp, "ящик не ранил: {hp} → {left}");
}

#[test]
fn ghost_beetle_runs_through_the_grate_to_the_hero() {
    // 9.6а: в полигоне жук-призрак видит героя за решёткой и проходит сквозь неё.
    let mut w = polygon();
    let mut t = run(&mut w, 0.0, 0.5);
    let e = w.find("жук-призрак").unwrap();
    let start = w
        .world_mut()
        .get::<crate::world::Target>(e)
        .unwrap()
        .dummy
        .body
        .pos[0];
    let mut crossed = false;
    for _ in 0..240 {
        w.set_player_body(reyvec_game::Body::new([-10.2, -0.6]));
        t = run(&mut w, t, 1.0 / 60.0);
        let x = w
            .world_mut()
            .get::<crate::world::Target>(e)
            .unwrap()
            .dummy
            .body
            .pos[0];
        crossed |= x > -10.5;
    }
    assert!(start < -10.7, "жук начинает за решёткой: {start}");
    assert!(crossed, "жук прошёл сквозь решётку");
}

#[test]
fn magnet_holds_the_iron_bar_in_the_air() {
    // 9.6б: в полигоне магнит поднимает железный брусок, а деревянный ящик рядом лежит.
    let mut w = polygon();
    run(&mut w, 0.0, 3.0);
    let bar = place(&mut w, "железный брусок").at;
    let wood = place(&mut w, "деревянный ящик").at;
    eprintln!("брусок {bar:?}, ящик {wood:?}");
    assert!(bar[1] > -0.6, "брусок в воздухе: {bar:?}");
    assert!(wood[1] < -0.7, "дерево на полу: {wood:?}");
}

fn press_grab(w: &mut SceneWorld, t: f64, held: &[reyvec_game::Action]) -> f64 {
    use reyvec_game::{Action, InputFrame};
    w.set_input(InputFrame::new(held, &[Action::Grab]));
    let t = run(w, t, 1.0 / 60.0);
    w.set_input(InputFrame::new(held, &[]));
    t
}

fn dummy_hp(w: &mut SceneWorld, name: &str) -> u32 {
    let e = w.find(name).unwrap();
    w.world_mut()
        .get::<crate::world::Target>(e)
        .unwrap()
        .dummy
        .hp
}

#[test]
fn hero_lifts_the_wooden_crate_and_throws_it_at_the_dummy() {
    // 9.6в: на полигоне герой берёт деревянный ящик, несёт его над головой и бросает в
    // манекен под полкой.
    let mut w = polygon();
    let mut t = run(&mut w, 0.0, 1.0);
    let hp = dummy_hp(&mut w, "манекен под полкой");
    let mut body = reyvec_game::Body::new([-7.66, -0.64]);
    body.facing = -1.0;
    w.set_player_body(body);
    t = run(&mut w, t, 0.3);
    t = press_grab(&mut w, t, &[]);
    t = run(&mut w, t, 0.5);
    let hero = w.player_body().unwrap();
    let held = place(&mut w, "деревянный ящик").at;
    eprintln!("герой {:?}, ящик {held:?}", hero.pos);
    assert!(
        held[1] > hero.pos[1] + 0.14 + 0.05,
        "ящик не над головой: {held:?}"
    );
    assert!((held[0] - hero.pos[0]).abs() < 0.06);
    // Бросок влево: ящик бьёт манекен.
    t = press_grab(&mut w, t, &[]);
    run(&mut w, t, 1.0);
    let left = dummy_hp(&mut w, "манекен под полкой");
    let at = place(&mut w, "деревянный ящик").at;
    eprintln!("здоровье манекена {hp} → {left}, ящик {at:?}");
    assert!(left < hp, "бросок не ранил: {hp} → {left}");
}

#[test]
fn hero_drags_the_stone_plate_slowly() {
    // 9.6в: каменную плиту не поднять, её тянут волоком, и герой идёт медленнее.
    use reyvec_game::Action::Left;
    let mut w = polygon();
    let mut t = run(&mut w, 0.0, 0.5);
    let start = place(&mut w, "каменная плита").at;
    // Герой вплотную слева, смотрит на плиту.
    let mut body = reyvec_game::Body::new([start[0] - 0.13 - 0.07 - 0.03, -0.64]);
    body.facing = 1.0;
    w.set_player_body(body);
    t = run(&mut w, t, 0.2);
    t = press_grab(&mut w, t, &[]);
    // Идёт влево, держа плиту.
    let from = w.player_body().unwrap().pos[0];
    w.set_input(reyvec_game::InputFrame::new(&[Left], &[]));
    t = run(&mut w, t, 1.0);
    let hero = w.player_body().unwrap();
    let plate = place(&mut w, "каменная плита").at;
    let walked = from - hero.pos[0];
    eprintln!("герой прошёл {walked:.2}, плита {start:?} → {plate:?}");
    assert!(walked > 0.4 && walked < 1.6 * 0.9, "{walked}");
    assert!(
        start[0] - plate[0] > walked - 0.08,
        "плита отстала: {plate:?}"
    );
    // Отпустил — плита остаётся, герой уходит.
    // Скорость сразу полная (дальше слева вращается звезда, и через 0,2 с герой
    // упирается в неё, поэтому смотрим только первые шаги).
    t = press_grab(&mut w, t, &[Left]);
    let left_at = place(&mut w, "каменная плита").at;
    let mut fastest: f64 = 0.0;
    for _ in 0..4 {
        t = run(&mut w, t, 1.0 / 60.0);
        fastest = fastest.max(-w.player_body().unwrap().vel[0]);
    }
    run(&mut w, t, 0.4);
    let plate = place(&mut w, "каменная плита").at;
    eprintln!("без плиты скорость {fastest:.2}, плита {plate:?}");
    assert!(fastest > 1.5, "{fastest}");
    // Плита в голубой зоне слабой тяжести: скользит дальше, но недалеко.
    assert!(
        (plate[0] - left_at[0]).abs() < 0.3,
        "{left_at:?} → {plate:?}"
    );
}

fn stress() -> SceneWorld {
    let path = std::path::Path::new(EXAMPLE_DIR).join("physics-stress.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap()
}

#[test]
#[ignore = "замер: cargo test --release -p reyvec-scene stress_scene_timing -- --ignored --nocapture"]
fn stress_scene_timing() {
    let mut w = stress();
    let mut t = 0.0;
    let mut worst = 0.0f64;
    for second in 0..12 {
        let mut sum = 0.0;
        let mut logic = 0.0;
        for _ in 0..60 {
            t += 1.0 / 60.0;
            let started = std::time::Instant::now();
            w.update_at(t);
            logic += started.elapsed().as_secs_f64() * 1000.0;
            sum += w.snapshot().physics.unwrap().step_ms;
        }
        let s = w.snapshot().physics.unwrap();
        worst = worst.max(sum / 60.0);
        eprintln!(
            "{second:2} с: тел {} спят {} — физика {:.2} мс, логика {:.2} мс",
            s.bodies,
            s.sleeping,
            sum / 60.0,
            logic / 60.0
        );
    }
    eprintln!("худшая секунда: физика {worst:.2} мс");
}

/// Места всех тел предметов по имени.
fn body_places(w: &mut SceneWorld) -> Vec<(String, [f64; 2], f64)> {
    let mut q = w.world_mut().query::<(
        &bevy_ecs::name::Name,
        &crate::world::Placement,
        &crate::world::PhysBody,
    )>();
    let mut v: Vec<_> = q
        .iter(w.world_mut())
        .map(|(n, p, _)| (n.as_str().to_string(), p.at, p.angle))
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

#[test]
fn same_steps_give_the_same_result() {
    // 9.7: на одном ПК тот же файл и те же шаги — те же места до последнего бита.
    // Полигон: сочленения, мягкие тела, выброс тел, касания; плюс герой берёт и бросает.
    let play = || {
        let mut w = polygon();
        let mut t = run(&mut w, 0.0, 1.0);
        let mut body = reyvec_game::Body::new([-7.66, -0.64]);
        body.facing = -1.0;
        w.set_player_body(body);
        t = run(&mut w, t, 0.3);
        t = press_grab(&mut w, t, &[]);
        t = run(&mut w, t, 0.5);
        t = press_grab(&mut w, t, &[]);
        w.set_pointer(crate::Pointer {
            at: [-0.3, -0.6],
            held: false,
            blast: true,
        });
        run(&mut w, t, 2.0);
        body_places(&mut w)
    };
    let (a, b) = (play(), play());
    assert_eq!(a.len(), b.len());
    let differ: Vec<_> = a.iter().zip(&b).filter(|(x, y)| x != y).take(5).collect();
    assert!(differ.is_empty(), "разошлись: {differ:?}");
}

#[test]
fn stress_scene_falls_asleep_and_a_blast_wakes_only_its_corner() {
    // 9.7: 2 000 тел засыпают; взрыв у корзины будит шары, а пирамида и стена спят:
    // уровень неподвижен и не связывает кучи в одну.
    let mut w = stress();
    let t = run(&mut w, 0.0, 8.0);
    let count = |w: &mut SceneWorld| {
        let mut m: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
        for (n, s) in w.bodies_sleeping() {
            let e = m
                .entry(n.split(' ').next().unwrap().to_string())
                .or_default();
            e.0 += 1;
            e.1 += usize::from(s);
        }
        m
    };
    let m = count(&mut w);
    eprintln!("через 8 с: {m:?}");
    assert_eq!(m.values().map(|v| v.0).sum::<usize>(), 2000);
    assert!(m.values().all(|v| v.1 == v.0), "не все спят: {m:?}");
    w.set_pointer(crate::Pointer {
        at: [1.8, -0.5],
        held: false,
        blast: true,
    });
    run(&mut w, t, 0.3);
    let m = count(&mut w);
    eprintln!("после взрыва: {m:?}");
    assert!(m["шар"].1 < 100, "шары проснулись: {m:?}");
    assert_eq!(m["кубик"].1, 820, "пирамида спит");
    assert_eq!(m["ящик"].1, 500, "стена спит");
}

/// Сцена-нагрузка скриптов (9.20): 200 предметов со скриптами собираются и шагают.
#[test]
fn scripts_stress_scene_runs_200_scripts() {
    let path = std::path::Path::new(EXAMPLE_DIR).join("scripts-stress.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    run(&mut w, 0.0, 2.0);
    let started = std::time::Instant::now();
    run(&mut w, 2.0, 6.0);
    let info = w.snapshot().draw.scripts;
    eprintln!(
        "скрипты: предметов {}, шаг {:.3} мс; 360 шагов логики по {:.3} мс",
        info.actors,
        info.step_ms,
        started.elapsed().as_secs_f64() * 1000.0 / 360.0
    );
    assert_eq!(info.actors, 200);
    assert!(info.errors.is_empty(), "{:?}", info.errors);
    assert!(info.step_ms > 0.0);
}

#[test]
fn water_bench_scene_flows_and_draws() {
    let path = std::path::Path::new(EXAMPLE_DIR).join("water-methods.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    // Пруд: уровень -0,45, дно -0,78.
    let s = w.water_at([2.0, -0.6]).expect("в пруду");
    assert!((s.surface + 0.45).abs() < 1e-5, "{s:?}");
    // В правом колене U-трубки сначала сухо.
    assert!(w.water_at([-0.5, -0.7]).is_none());
    run(&mut w, 0.0, 15.0);
    let scene = w.snapshot();
    let info = scene.water.expect("в сцене есть вода");
    eprintln!("вода: {info:?}");
    assert_eq!(info.bodies, 2);
    assert_eq!(info.cells, 200 * 56);
    // Колено наполнилось почти до уровня левого.
    let right = w.water_at([-0.5, -0.7]).expect("правое колено наполнилось");
    let left = w.water_at([-1.2, -0.7]).expect("левое колено");
    assert!(
        (right.surface - left.surface).abs() < 0.05,
        "{left:?} {right:?}"
    );
    // Плотина: вода добежала до правой стенки ящика.
    assert!(w.water_at([-1.7, -0.77]).is_some(), "волна не дошла");
    // Бассейн под родником: ветер влево (зона) поднял воду у левой стенки.
    let windward = w.water_at([0.0, -0.77]).expect("бассейн слева");
    let lee = w.water_at([0.55, -0.77]);
    eprintln!("бассейн: {windward:?} {lee:?}");
    assert!(
        lee.is_none_or(|l| windward.surface > l.surface + 0.02),
        "ветер не нагнал воду: {windward:?} {lee:?}"
    );
    // Вода рисуется: прямоугольники воды — экземпляры одной формы.
    let drawn = scene
        .items
        .iter()
        .filter(|i| matches!(i, reyvec_vector::SceneItem::Shape(_)))
        .count();
    assert!(drawn > 150, "нарисовано {drawn}");
}

#[test]
fn earth_hills_hold_hero_and_bodies() {
    use reyvec_game::{Action, InputFrame};
    let path = std::path::Path::new(EXAMPLE_DIR).join("earth-hills.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    let mut lib = library();
    let started = std::time::Instant::now();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let crate::EarthInfo { cells, chunks, .. } = w.earth_info().expect("земля");
    eprintln!(
        "земля: клеток {cells}, кусков {chunks}, сборка {:.0} мс",
        started.elapsed().as_secs_f64() * 1000.0
    );
    assert_eq!(cells, 480 * 120);
    assert!(chunks >= 8, "{chunks}");
    // Глубоко внизу — камень, высоко над холмами — пусто.
    let stone = (0..20).any(|k| {
        w.earth_at([0.0, -1.59 + k as f32 * 0.025]) == Some(reyvec_terrain::Matter::Stone)
    });
    assert!(stone, "внизу нет камня");
    assert_eq!(w.earth_at([0.0, 1.35]), Some(reyvec_terrain::Matter::Empty));
    // Герой падает на землю и стоит на ней.
    let t = run(&mut w, 0.0, 2.0);
    let (body, _) = w.heroes()[0];
    assert!(body.on_ground, "{body:?}");
    let ground = body.pos[1];
    assert!(ground > -1.0 && ground < 1.0, "{body:?}");
    // Бежит вправо по холмам: вверх и вниз, не застревая.
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    let started = std::time::Instant::now();
    let t = run(&mut w, t, 4.0);
    let step_ms = started.elapsed().as_secs_f64() * 1000.0 / 240.0;
    let (after, _) = w.heroes()[0];
    eprintln!("герой: {body:?} → {after:?}, шаг {step_ms:.2} мс");
    assert!(after.pos[0] - body.pos[0] > 3.0, "{body:?} → {after:?}");
    // Ящики и мяч лежат на земле, а не провалились.
    w.set_input(InputFrame::new(&[], &[]));
    run(&mut w, t, 3.0);
    for name in ["ящик 1", "ящик 2", "мяч"] {
        let p = place(&mut w, name);
        assert!(p.at[1] > -1.0, "{name} провалился: {:?}", p.at);
        let below = w.earth_at([p.at[0] as f32, p.at[1] as f32 - 0.12]);
        assert!(below.is_some_and(|m| m.solid()), "{name} висит: {:?}", p.at);
    }
    // Земля рисуется: заливки и кромки кусков.
    let scene = w.snapshot();
    let drawn = scene
        .items
        .iter()
        .filter(|i| matches!(i, reyvec_vector::SceneItem::Shape(_)))
        .count();
    assert!(drawn >= chunks * 2, "нарисовано {drawn}");
}

#[test]
fn blast_digs_a_crater_and_rebuilds_only_nearby_chunks() {
    use reyvec_terrain::Matter;
    let path = std::path::Path::new(EXAMPLE_DIR).join("earth-hills.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let mut t = run(&mut w, 0.0, 0.5);
    // Поверхность над x = 3: первая твёрдая клетка сверху.
    let x = 3.0f32;
    let top = (0..120)
        .map(|k| 1.39 - k as f32 * 0.025)
        .find(|&y| w.earth_at([x, y]).is_some_and(|m| m.solid()))
        .expect("земля под x = 3");
    let at = [x, top - 0.05];
    let live = lib.live();
    w.set_pointer(Pointer {
        at: [f64::from(at[0]), f64::from(at[1])],
        held: false,
        blast: true,
    });
    t += 1.0 / 60.0;
    w.update_at(t);
    assert_eq!(w.earth_at(at), Some(Matter::Empty), "воронки нет");
    let info = w.earth_info().expect("земля");
    eprintln!("воронка: {info:?}");
    assert!((1..=4).contains(&info.rebuilt), "{info:?}");
    // Новые фигуры ушли в набор, куски их взяли.
    w.exchange_shapes(&mut lib);
    assert!(lib.live() > live, "новых фигур нет");
    let after_first = lib.live();
    // Второй взрыв там же: фигуры первой перестройки убираются из набора.
    w.set_pointer(Pointer {
        at: [f64::from(at[0]), f64::from(at[1])],
        held: false,
        blast: true,
    });
    t += 1.0 / 60.0;
    w.update_at(t);
    w.exchange_shapes(&mut lib);
    assert!(lib.live() <= after_first, "{} > {after_first}", lib.live());
    // Скрипт или консоль засыпают воронку камнем.
    w.dig(at, 0.1, Matter::Stone);
    t += 1.0 / 60.0;
    w.update_at(t);
    w.exchange_shapes(&mut lib);
    assert_eq!(w.earth_at(at), Some(Matter::Stone));
    // Мир дальше шагает, рисуется и держит героя.
    run(&mut w, t, 1.0);
    let (body, _) = w.heroes()[0];
    assert!(body.on_ground, "{body:?}");
}

#[test]
fn water_cells_stop_at_earth_and_flow_when_it_is_dug() {
    // Вода 40 × 20 клеток в рамке, слева налита; земля — плотина посередине.
    let mut water = vec![format!("#{}#", ".".repeat(38))];
    for j in 0..18 {
        let fill = if j >= 8 { '~' } else { '.' };
        water.push(format!(
            "#{}{}#",
            fill.to_string().repeat(18),
            ".".repeat(20)
        ));
    }
    water.push("#".repeat(40));
    let earth: Vec<String> = (0..20)
        .map(|_| format!("{}###{}", ".".repeat(19), ".".repeat(18)))
        .collect();
    let quote = |rows: &[String]| {
        rows.iter()
            .map(|r| format!("\"{r}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let text = format!(
        "(format: \"reyvec-scene\", version: 1, \
         water: [(method: Cells(at: (0.0, 0.0), cell: 0.05, picture: [{}]))], \
         earth: [(shape: Picture(at: (0.0, 0.0), cell: 0.05, rows: [{}]))])",
        quote(&water),
        quote(&earth)
    );
    let file = SceneFile::parse_in(&text, None).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let right = |w: &SceneWorld| {
        (24..38)
            .filter(|&i| w.water_at([i as f32 * 0.05 + 0.025, 0.075]).is_some())
            .count()
    };
    let t = run(&mut w, 0.0, 2.0);
    assert_eq!(right(&w), 0, "вода прошла сквозь землю");
    assert!(w.water_at([0.5, 0.2]).is_some(), "слева воды нет");
    // Прорыли плотину внизу: вода бежит направо.
    w.dig([1.0, 0.2], 0.2, reyvec_terrain::Matter::Empty);
    run(&mut w, t, 3.0);
    assert!(right(&w) > 8, "вода не пошла: {}", right(&w));
}

#[test]
fn wind_zone_piles_cells_water_to_one_side() {
    // Ящик 40 × 20 клеток, вода налита до половины; зона ветра вправо над всем ящиком.
    let mut water = vec![format!("#{}#", ".".repeat(38))];
    for j in 0..18 {
        let fill = if j >= 9 { '~' } else { '.' };
        water.push(format!("#{}#", fill.to_string().repeat(38)));
    }
    water.push("#".repeat(40));
    let rows = water
        .iter()
        .map(|r| format!("\"{r}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!(
        "(format: \"reyvec-scene\", version: 1, \
         water: [(method: Cells(at: (0.0, 0.0), cell: 0.05, picture: [{rows}]))], \
         nodes: [(name: \"ветер\", at: (1.0, 0.5), zone: (size: (2.0, 1.0), wind: (1.0, 0.0)))])"
    );
    let file = SceneFile::parse_in(&text, None).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    // Высота столба воды в столбце i (клетки снизу вверх).
    let depth = |w: &SceneWorld, i: usize| {
        (1..19)
            .filter(|&j| {
                w.water_at([i as f32 * 0.05 + 0.025, j as f32 * 0.05 + 0.025])
                    .is_some()
            })
            .count()
    };
    let before = (depth(&w, 3), depth(&w, 36));
    run(&mut w, 0.0, 3.0);
    let (left, right) = (depth(&w, 3), depth(&w, 36));
    assert!(
        right >= left + 3,
        "ветер не нагнал воду: было {before:?}, стало слева {left}, справа {right}"
    );
}

#[test]
fn hero_swims_in_the_pond_and_makes_ripples() {
    use reyvec_game::{Action, InputFrame};
    let path = std::path::Path::new(EXAMPLE_DIR).join("water-methods.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    // Герой стоит в пруду (уровень −0,45, дно −0,78): всплывает, голова над водой.
    let mut t = run(&mut w, 0.0, 3.0);
    let (b, _) = w.heroes()[0];
    let top = b.pos[1] + 0.14;
    assert!(!b.on_ground, "стоит на дне: {b:?}");
    assert!(top > -0.45 && top < -0.45 + 0.12, "голова {top}");
    // Плывёт вправо.
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    t = run(&mut w, t, 1.0);
    let (b2, _) = w.heroes()[0];
    assert!(b2.pos[0] - b.pos[0] > 0.4, "{b:?} → {b2:?}");
    // Выпрыгивает и падает обратно: по воде идёт рябь.
    w.set_input(InputFrame::new(&[Action::Jump], &[Action::Jump]));
    t = run(&mut w, t, 1.0 / 60.0);
    w.set_input(InputFrame::new(&[Action::Jump], &[]));
    t = run(&mut w, t, 0.2);
    let (up, _) = w.heroes()[0];
    assert!(up.pos[1] - 0.14 > -0.45, "не выпрыгнул: {up:?}");
    w.set_input(InputFrame::new(&[], &[]));
    // Падает в воду: брызги (10.10) летят и пропадают.
    let mut drops = 0;
    for _ in 0..36 {
        t = run(&mut w, t, 1.0 / 60.0);
        drops = drops.max(w.water_drops());
    }
    assert!(drops >= 2, "брызг нет");
    // Пока идёт рябь, верх воды гладкий: срезы с треугольниками и кромка.
    let shapes = w
        .snapshot()
        .items
        .iter()
        .filter(|i| matches!(i, reyvec_vector::SceneItem::Shape(_)))
        .count();
    assert!(shapes > 200, "нарисовано {shapes}");
    run(&mut w, t, 1.5);
    assert_eq!(w.water_drops(), 0, "капли не пропали");
    let ripples = w
        .water_at([2.0, -0.47])
        .map(|s| s.surface)
        .into_iter()
        .chain((0..40).filter_map(|k| w.water_at([1.1 + k as f32 * 0.08, -0.6]).map(|s| s.surface)))
        .any(|s| (s + 0.45).abs() > 1e-3);
    assert!(ripples, "ряби нет");
}

fn water_bench() -> SceneWorld {
    let path = std::path::Path::new(EXAMPLE_DIR).join("water-methods.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap()
}

/// Зф.2: голова героя под водой — звуки глухие; вынырнул — снова как у уровня.
#[test]
fn hero_hears_muffled_sounds_under_water() {
    let mut w = water_bench();
    let mut t = run(&mut w, 0.0, 0.2);
    let mut body = w.player_body().unwrap();
    body.pos = [2.0, -0.7];
    body.vel = [0.0, 0.0];
    w.set_player_body(body);
    t = run(&mut w, t, 1.0 / 60.0);
    assert_eq!(w.snapshot().acoustics, reyvec_frame::Acoustics::UNDERWATER);
    body.pos = [2.0, 0.5];
    w.set_player_body(body);
    run(&mut w, t, 1.0 / 60.0);
    assert_eq!(w.snapshot().acoustics, reyvec_frame::Acoustics::OPEN);
}

#[test]
fn wood_floats_stone_sinks_in_the_pond() {
    let mut w = water_bench();
    let mut t = run(&mut w, 0.0, 4.0);
    // Пруд: уровень −0,45, дно −0,78.
    let crate_ = place(&mut w, "ящик").at;
    assert!(
        (crate_[1] + 0.45).abs() < 0.06,
        "ящик не плавает: {crate_:?}"
    );
    let ball = place(&mut w, "мяч").at;
    assert!((ball[1] + 0.45).abs() < 0.06, "мяч не плавает: {ball:?}");
    let stone = place(&mut w, "камень").at;
    assert!(stone[1] < -0.7, "камень не утонул: {stone:?}");
    // Утопили ящик мышью у дна — отпустили — всплыл.
    assert!(w.move_body("ящик", [1.6, -0.68]));
    t = run(&mut w, t, 2.5);
    let up = place(&mut w, "ящик").at;
    assert!((up[1] + 0.45).abs() < 0.06, "ящик не всплыл: {up:?}");
    let _ = t;
}

#[test]
fn save_keeps_water_and_dug_earth() {
    // Вода клеток 2D и земля из рисунка: плотина посередине (как в 10.7б).
    let mut water = vec![format!("#{}#", ".".repeat(38))];
    for j in 0..18 {
        let fill = if j >= 8 { '~' } else { '.' };
        water.push(format!(
            "#{}{}#",
            fill.to_string().repeat(18),
            ".".repeat(20)
        ));
    }
    water.push("#".repeat(40));
    let earth: Vec<String> = (0..20)
        .map(|_| format!("{}###{}", ".".repeat(19), ".".repeat(18)))
        .collect();
    let quote = |rows: &[String]| {
        rows.iter()
            .map(|r| format!("\"{r}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let text = format!(
        "(format: \"reyvec-scene\", version: 1, \
         water: [(method: Cells(at: (0.0, 0.0), cell: 0.05, picture: [{}]))], \
         earth: [(shape: Picture(at: (0.0, 0.0), cell: 0.05, rows: [{}]))])",
        quote(&water),
        quote(&earth)
    );
    let file = SceneFile::parse_in(&text, None).unwrap();
    let make = || SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let mut w = make();
    let t = run(&mut w, 0.0, 0.5);
    w.dig([1.0, 0.2], 0.2, reyvec_terrain::Matter::Empty);
    run(&mut w, t, 3.0);
    let right = |w: &SceneWorld| {
        (24..38)
            .filter(|&i| w.water_at([i as f32 * 0.05 + 0.025, 0.075]).is_some())
            .count()
    };
    assert!(right(&w) > 8, "вода не пошла");
    let state = w.save();
    assert_eq!((state.water.len(), state.earth.len()), (1, 1));
    let back = SaveState::parse(&state.to_text()).unwrap();
    assert_eq!(back, state, "текст читается обратно тем же");

    // Новый мир: плотина целая, справа сухо. После загрузки — прорыта, вода справа.
    let mut fresh = make();
    let t2 = run(&mut fresh, 0.0, 0.2);
    assert_eq!(right(&fresh), 0);
    fresh.load(&back).unwrap();
    run(&mut fresh, t2, 1.0 / 60.0);
    assert_eq!(
        fresh.earth_at([1.0, 0.2]),
        Some(reyvec_terrain::Matter::Empty)
    );
    assert!(right(&fresh) > 8, "вода не вернулась: {}", right(&fresh));
    // Сохранение от другого водоёма — ошибка, мир не тронут.
    let mut other = back.clone();
    other.water[0] = "00ff".into();
    let err = fresh.load(&other).unwrap_err();
    assert!(err.contains("водоём 1"), "{err}");
}

#[test]
fn sluices_puzzle_fills_the_pit_and_opens_the_grate() {
    use crate::WireAction;
    let path = std::path::Path::new(EXAMPLE_DIR).join("sluices.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    // Уровень в яме: самая высокая точка столба x = −0,7, где вода.
    let level = |w: &SceneWorld| {
        (0..60)
            .map(|j| -1.0 + j as f32 * 0.05 + 0.025)
            .filter(|&y| w.water_at([-0.7, y]).is_some())
            .fold(-1.0f32, f32::max)
    };
    let mut t = run(&mut w, 0.0, 1.0);
    assert!(level(&w) < -0.9, "яма не сухая: {}", level(&w));
    // Шлюз закрыт: вода стоит в хранилище.
    let res = w.water_at([-3.0, -0.5]).map(|s| s.surface);
    assert!(res.is_some_and(|s| s > 0.3), "хранилище: {res:?}");
    // Открыли шлюз: вода перетекла и встала около −0,3 по обе стороны.
    assert!(w.wire("шлюз", WireAction::Open));
    t = run(&mut w, t, 8.0);
    let half = level(&w);
    assert!((-0.45..-0.1).contains(&half), "после шлюза {half}");
    // Закрыли, включили насос: цистерна уходит в яму.
    w.wire("шлюз", WireAction::Close);
    t = run(&mut w, t, 2.0);
    assert!(w.wire("насос", WireAction::Start));
    assert_eq!(w.pump_running("насос"), Some(true));
    t = run(&mut w, t, 20.0);
    let full = level(&w);
    assert!(full > 0.65, "насос не поднял воду: {full}");
    // Хранилище за закрытым шлюзом не поднялось — вода не прошла сквозь заслонку.
    let back = w.water_at([-3.0, -0.9]).map(|s| s.surface);
    assert!(
        back.is_some_and(|s| s < half + 0.08),
        "вода прошла сквозь шлюз: {back:?}"
    );
    // Датчик залило — решётка открылась.
    assert!(w.door("решётка").unwrap().want, "решётка закрыта");
    let fired = w.recent_signals();
    assert!(
        fired
            .iter()
            .any(|(_, n, s)| n == "датчик" && *s == crate::Signal::Flooded)
    );
    // Плот всплыл.
    let raft = place(&mut w, "плот").at;
    assert!(raft[1] > 0.6, "плот не всплыл: {raft:?}");
    // Сохранение помнит насос и датчик.
    let state = w.save();
    let pump = state.items.iter().find(|i| i.name == "насос").unwrap();
    assert_eq!(pump.pump, Some(true));
    let _ = t;
    // Не тот порядок (насос при открытом шлюзе): вода растекается на обе стороны,
    // до датчика не доходит, решётка закрыта.
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    w.wire("шлюз", WireAction::Open);
    w.wire("насос", WireAction::Start);
    run(&mut w, 0.0, 30.0);
    let wrong = level(&w);
    assert!(
        wrong < 0.5,
        "и без закрытого шлюза дошло до датчика: {wrong}"
    );
    assert!(
        !w.door("решётка").unwrap().want,
        "решётка открылась не по делу"
    );
}

#[test]
fn source_fills_and_drain_empties_the_box() {
    use crate::WireAction;
    // Ящик 2 × 1 м: стенки по краю, внутри пусто.
    let rows: Vec<String> = (0..20)
        .map(|j| {
            (0..40)
                .map(|i| {
                    if i == 0 || i == 39 || j == 19 {
                        '#'
                    } else {
                        '.'
                    }
                })
                .collect()
        })
        .map(|r: String| format!("\"{r}\""))
        .collect();
    let text = format!(
        "(format: \"reyvec-scene\", version: 1, \
         water: [(method: Cells(at: (0.0, 0.0), cell: 0.05, picture: [{}]))], \
         nodes: [(name: \"родник\", at: (1.0, 0.8), pump: (to: (0.0, 0.0), rate: 0.2, run: true)), \
                 (name: \"сток\", at: (1.0, 0.1), pump: (from: (0.0, 0.0), rate: 0.3))])",
        rows.join(", ")
    );
    let file = SceneFile::parse_in(&text, None).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let surface = |w: &SceneWorld| w.water_at([1.0, 0.07]).map_or(0.0, |s| s.surface);
    let mut t = run(&mut w, 0.0, 3.0);
    let full = surface(&w);
    // 0,6 м² на 1,9 м ширины — около 0,3 м над дном (дно на 0,05).
    assert!((0.25..0.45).contains(&full), "родник налил: {full}");
    w.wire("родник", WireAction::Stop);
    assert!(w.wire("сток", WireAction::Start));
    t = run(&mut w, t, 6.0);
    let left = w.water_at([1.0, 0.07]);
    assert!(
        left.is_none_or(|s| s.surface < 0.1),
        "сток не слил: {left:?}"
    );
    let _ = t;
}
