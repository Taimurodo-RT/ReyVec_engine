//! Проверки физики.

use super::*;

const DT: f64 = 1.0 / 60.0;

fn floor() -> (u64, Collider) {
    (
        1,
        Collider::solid(Aabb {
            min: [-5.0, -1.0],
            max: [5.0, -0.8],
        }),
    )
}

#[test]
fn box_falls_lands_and_rests_on_the_floor() {
    let mut w = Physics::new(9.3);
    let b = w.add([0.0, 0.0], 0.0, [0.0, 0.0], &BodyDesc::default());
    for _ in 0..180 {
        w.set_solids([floor()]);
        w.step(DT);
    }
    let (at, angle) = w.pose(b).unwrap();
    assert!((at[1] - (-0.8 + 0.075)).abs() < 0.01, "{at:?}");
    assert!(angle.abs() < 1.0 && w.velocity(b).unwrap()[1].abs() < 0.01);
}

#[test]
fn hero_pushes_a_box_and_can_stand_on_it() {
    let mut w = Physics::new(9.3);
    let b = w.add([0.3, -0.725], 0.0, [0.0, 0.0], &BodyDesc::default());
    let hero_half = [0.07, 0.14];
    // Герой идёт вправо и упирается в ящик: ящик едет.
    let mut x = 0.0;
    for _ in 0..90 {
        x += 1.0 * DT;
        let hero = Collider::solid(Aabb::around([x, -0.66], hero_half));
        w.set_solids([floor(), (2, hero)]);
        w.step(DT);
    }
    let (at, _) = w.pose(b).unwrap();
    assert!(
        at[0] > x + 0.07 + 0.07,
        "ящик впереди героя: {at:?}, герой {x}"
    );
    assert!(at[0] > 0.6, "ящик сдвинулся: {at:?}");
    // Для героя ящик — платформа сверху.
    let surf = w.surfaces(&[b], 100);
    assert!(
        surf[0].pushable && (surf[0].aabb.max[1] - -0.65).abs() < 0.01,
        "{:?}",
        surf[0].aabb
    );
    // Героя больше нет — его тело убрано, ящик стоит.
    w.set_solids([floor()]);
    w.step(DT);
    assert_eq!(w.movers.len(), 1);
}

#[test]
fn kicked_debris_flies_spins_and_does_not_pass_walls() {
    let mut w = Physics::new(9.3);
    let d = BodyDesc {
        size: [0.04, 0.04],
        ..BodyDesc::default()
    };
    let wall = (
        3,
        Collider::solid(Aabb {
            min: [1.0, -0.8],
            max: [1.02, 1.0],
        }),
    );
    let bits: Vec<BodyId> = (0..10)
        .map(|i| w.add([0.0, -0.5 + 0.05 * i as f64], 0.0, [0.0, 0.0], &d))
        .collect();
    for (i, b) in bits.iter().enumerate() {
        w.kick(*b, [12.0, 1.0], 20.0 + i as f64);
    }
    for _ in 0..120 {
        w.set_solids([floor(), wall]);
        w.step(DT);
    }
    for b in &bits {
        let (at, _) = w.pose(*b).unwrap();
        assert!(at[0] < 1.0 && at[1] > -0.81, "сквозь стену или пол: {at:?}");
    }
    w.remove(bits[0]);
    assert_eq!(w.len(), 9);
}

#[test]
fn slope_rolls_a_ball_down() {
    let mut w = Physics::new(9.3);
    let ball = w.add(
        [0.3, 0.0],
        0.0,
        [0.0, 0.0],
        &BodyDesc {
            size: [0.1, 0.1],
            shape: BodyShape::Ball,
            ..BodyDesc::default()
        },
    );
    let slope = Collider::slope(
        Aabb {
            min: [0.0, -0.8],
            max: [0.5, -0.3],
        },
        0.5,
    );
    for _ in 0..90 {
        w.set_solids([floor(), (4, slope)]);
        w.step(DT);
    }
    let (at, _) = w.pose(ball).unwrap();
    assert!(at[0] < 0.0, "мяч скатился влево: {at:?}");
}

/// Пол на шаге: уровень приходит в физику каждый шаг, как в сцене.
fn step_with_floor(w: &mut Physics, steps: usize) {
    for _ in 0..steps {
        w.set_solids([floor()]);
        w.step(DT);
    }
}

fn boxy(size: f64) -> BodyDesc {
    BodyDesc {
        size: [size, size],
        ..BodyDesc::default()
    }
}

#[test]
fn pyramid_of_twenty_rows_stands() {
    // 210 ящиков по 0,07: так стоит пирамида полигона. За первую секунду стопка
    // проседает на 3 см (контакты Rapier чуть мягкие: по 1,5 мм на слой), дальше стоит
    // намертво и засыпает: верхний ящик не двигается, не съезжает и не наклоняется.
    let mut w = Physics::new(9.3);
    let s = 0.07;
    let mut top = None;
    for row in 0..20 {
        for i in 0..(20 - row) {
            let x = (i as f64 - (19 - row) as f64 * 0.5) * s;
            let y = -0.8 + s * 0.5 + row as f64 * s;
            top = Some((w.add([x, y], 0.0, [0.0, 0.0], &boxy(s)), [x, y]));
        }
    }
    let (id, was) = top.unwrap();
    step_with_floor(&mut w, 60);
    let (settled, _) = w.pose(id).unwrap();
    step_with_floor(&mut w, 240);
    let (at, angle) = w.pose(id).unwrap();
    assert!(
        (at[0] - was[0]).abs() < 0.01 && (was[1] - at[1]) < 0.04 && angle.abs() < 1.0,
        "верх пирамиды сдвинулся: был {was:?}, стал {at:?}, угол {angle}"
    );
    assert!(
        (at[0] - settled[0]).abs() < 1e-3 && (at[1] - settled[1]).abs() < 1e-3,
        "пирамида ползёт: {settled:?} → {at:?}"
    );
    assert!(w.stats().sleeping > 150, "{:?}", w.stats());
}

#[test]
fn pendulum_on_hinge_swings_and_keeps_its_length() {
    let mut w = Physics::new(9.3);
    let bob = w.add([0.5, 0.0], 0.0, [0.0, 0.0], &boxy(0.05));
    let rod = JointDesc::new(JointKind::Rope { length: 0.5 }, [0.5, 0.0]);
    w.join(
        bob,
        None,
        &JointDesc {
            to_at: Some([0.0, 0.0]),
            ..rod
        },
    )
    .unwrap();
    let mut lowest: f64 = 0.0;
    let mut crossed = false;
    for _ in 0..120 {
        w.step(DT);
        let (at, _) = w.pose(bob).unwrap();
        lowest = lowest.min(at[1]);
        crossed |= at[0] < 0.0;
        let len = (at[0] * at[0] + at[1] * at[1]).sqrt();
        assert!(len < 0.52, "верёвка растянулась: {len}");
    }
    assert!(
        lowest < -0.45 && crossed,
        "маятник качнулся: {lowest}, {crossed}"
    );
}

#[test]
fn weld_holds_and_motor_turns_a_wheel() {
    let mut w = Physics::new(9.3);
    // Сварка: два ящика висят, сваренные с миром, и не падают.
    let a = w.add([0.0, 0.5], 0.0, [0.0, 0.0], &boxy(0.1));
    w.join(a, None, &JointDesc::new(JointKind::Weld, [0.0, 0.5]))
        .unwrap();
    // Колесо на шарнире с мотором, который через 0,5 с крутит обратно.
    let wheel = w.add(
        [1.0, 0.0],
        0.0,
        [0.0, 0.0],
        &BodyDesc {
            shape: BodyShape::Ball,
            size: [0.2, 0.2],
            ..BodyDesc::default()
        },
    );
    let motor = Motor {
        speed: 360.0,
        force: 10.0,
        flip: 0.5,
    };
    w.join(
        wheel,
        None,
        &JointDesc {
            motor: Some(motor),
            ..JointDesc::new(JointKind::Hinge { limits: None }, [1.0, 0.0])
        },
    )
    .unwrap();
    let mut angles = Vec::new();
    for i in 0..60 {
        w.step(DT);
        if i == 20 || i == 55 {
            angles.push(w.pose(wheel).unwrap().1);
        }
    }
    let (at, _) = w.pose(a).unwrap();
    assert!((at[1] - 0.5).abs() < 0.005, "сварка не держит: {at:?}");
    assert!(angles[0] > 100.0, "мотор крутит вперёд: {angles:?}");
    assert!(
        angles[1] < angles[0] - 50.0,
        "мотор повернул обратно: {angles:?}"
    );
}

#[test]
fn joint_breaks_under_a_heavy_load() {
    let mut w = Physics::new(9.3);
    let light = w.add([0.0, 0.0], 0.0, [0.0, 0.0], &boxy(0.05));
    let heavy = w.add(
        [0.5, 0.0],
        0.0,
        [0.0, 0.0],
        &BodyDesc {
            density: 400.0,
            ..boxy(0.1)
        },
    );
    let hold = |at| JointDesc {
        breaks: Some(20.0),
        ..JointDesc::new(JointKind::Hinge { limits: None }, at)
    };
    let j1 = w.join(light, None, &hold([0.0, 0.0])).unwrap();
    let j2 = w.join(heavy, None, &hold([0.5, 0.0])).unwrap();
    step_with_floor(&mut w, 30);
    assert!(w.joint_alive(j1), "лёгкий груз держится");
    assert!(!w.joint_alive(j2), "тяжёлый оборвался");
    assert_eq!(w.stats().broken, 1);
    assert_eq!(w.take_breaks().len(), 1);
}

#[test]
fn capsule_and_polygon_land_on_the_floor() {
    let mut w = Physics::new(9.3);
    let cap = w.add(
        [0.0, 0.0],
        30.0,
        [0.0, 0.0],
        &BodyDesc {
            size: [0.06, 0.2],
            shape: BodyShape::Capsule,
            ..BodyDesc::default()
        },
    );
    let tri = w.add(
        [0.5, 0.0],
        0.0,
        [0.0, 0.0],
        &BodyDesc {
            shape: BodyShape::Polygon(vec![[-0.1, -0.06], [0.1, -0.06], [0.0, 0.1], [0.0, 0.0]]),
            ..BodyDesc::default()
        },
    );
    step_with_floor(&mut w, 240);
    let (c, _) = w.pose(cap).unwrap();
    let (t, ta) = w.pose(tri).unwrap();
    // Капсула падает набок (низ у пола), треугольник стоит на стороне.
    assert!(c[1] < -0.73 && c[1] > -0.78, "капсула: {c:?}");
    assert!(
        (t[1] - (-0.8 + 0.06)).abs() < 0.02 && ta.abs() < 2.0,
        "треугольник: {t:?} {ta}"
    );
}

#[test]
fn rope_hangs_a_weight_and_jelly_rests_on_the_floor() {
    let mut w = Physics::new(9.3);
    let weight = w.add(
        [0.0, -0.3],
        0.0,
        [0.0, 0.0],
        &BodyDesc {
            shape: BodyShape::Ball,
            size: [0.08, 0.08],
            density: 20.0,
            ..BodyDesc::default()
        },
    );
    let rope = w.add_soft(&SoftDesc {
        pin: Pin::Start,
        attach_end: Some(weight),
        stiffness: 60.0,
        damping: 1.0,
        ..SoftDesc::new(SoftKind::Rope {
            from: [0.0, 0.5],
            to: [0.0, -0.26],
            count: 20,
        })
    });
    let jelly = w.add_soft(&SoftDesc {
        style: 3,
        ..SoftDesc::new(SoftKind::Jelly {
            center: [1.0, 0.0],
            radius: 0.12,
            count: 16,
        })
    });
    step_with_floor(&mut w, 240);
    let (at, _) = w.pose(weight).unwrap();
    assert!(
        at[1] > -0.4 && at[1] < -0.2,
        "груз висит на верёвке: {at:?}"
    );
    let jc = w.soft_center(jelly).unwrap();
    assert!(jc[1] > -0.8 && jc[1] < -0.62, "желе лежит на полу: {jc:?}");
    let views = w.soft_views();
    assert_eq!(views.len(), 2);
    let j = views.iter().find(|v| v.style == 3).unwrap();
    assert!(j.closed && j.points.len() == 16 && j.segments.len() == 16);
    assert!(w.soft_center(rope).is_some());
}

#[test]
fn net_tears_under_a_heavy_ball() {
    let mut w = Physics::new(9.3);
    let net = w.add_soft(&SoftDesc {
        pin: Pin::Sides,
        tear: Some(0.4),
        mass: 0.05,
        stiffness: 40.0,
        ..SoftDesc::new(SoftKind::Net {
            center: [0.0, 0.0],
            size: [0.8, 0.08],
            cols: 21,
            rows: 3,
        })
    });
    w.add(
        [0.0, 0.4],
        0.0,
        [0.0, -2.0],
        &BodyDesc {
            shape: BodyShape::Ball,
            size: [0.16, 0.16],
            density: 300.0,
            ..BodyDesc::default()
        },
    );
    step_with_floor(&mut w, 120);
    assert!(w.soft_pieces(net) > 1, "сетка порвалась");
}

#[test]
fn mouse_drags_a_box_and_blast_throws_it() {
    let mut w = Physics::new(9.3);
    let b = w.add([0.0, -0.725], 0.0, [0.0, 0.0], &boxy(0.15));
    step_with_floor(&mut w, 10);
    assert!(!w.grab([1.0, 1.0]), "мимо");
    assert!(w.grab([0.0, -0.7]));
    for _ in 0..60 {
        w.drag([0.5, 0.0]);
        w.set_solids([floor()]);
        w.step(DT);
    }
    let (at, _) = w.pose(b).unwrap();
    assert!(
        (at[0] - 0.5).abs() < 0.1 && (at[1] - 0.0).abs() < 0.12,
        "тянется к мыши: {at:?}"
    );
    assert!(w.grip_line().is_some());
    w.release();
    assert!(w.grip_line().is_none());
    w.blast([0.3, 0.0], 0.5, 4.0);
    let vel = w.velocity(b).unwrap();
    assert!(vel[0] > 1.0, "взрыв толкнул вправо: {vel:?}");
}

/// Тела, добавленные во время игры (выброс), падают на тонкую полку и не проходят
/// сквозь неё: они «пули», а полка — обычное тело. Когда «пулями» были все тела, кубики
/// пролетали сквозь полку: пули друг друга не проверяют.
#[test]
fn bodies_added_later_land_on_a_thin_welded_shelf() {
    let mut w = Physics::new(
        2.0 * 0.55 / (0.36 * 0.36), /* сила тяжести героя по умолчанию (Tuning в reyvec-game) */
    );
    let shelf = w.add(
        [0.25, -0.25],
        0.0,
        [0.0, 0.0],
        &BodyDesc {
            size: [0.5, 0.04],
            ..BodyDesc::default()
        },
    );
    w.join(shelf, None, &JointDesc::new(JointKind::Weld, [0.0, -0.25]));
    let cube = BodyDesc {
        size: [0.045, 0.045],
        density: 3.0,
        bullet: true,
        ..BodyDesc::default()
    };
    let mut cubes = Vec::new();
    for i in 1..=240 {
        if i % 15 == 0 && cubes.len() < 4 {
            let x = 0.1 + 0.1 * cubes.len() as f64;
            cubes.push(w.add([x, 0.55], 0.0, [0.0, 0.0], &cube));
        }
        step_with_floor(&mut w, 1);
    }
    for c in cubes {
        let (at, _) = w.pose(c).unwrap();
        assert!(at[1] > -0.25, "кубик провалился сквозь полку: {at:?}");
    }
}

#[test]
fn moved_hero_does_not_fling_what_it_stood_on() {
    // Герой стоял на ящике и появился в другом месте: ящик остаётся лежать (раньше
    // Rapier считал перенос быстрым движением и подбрасывал ящик).
    let mut w = Physics::new(9.3);
    let b = w.add([0.0, -0.725], 0.0, [0.0, 0.0], &BodyDesc::default());
    let hero = |x: f64, y: f64| (2, Collider::solid(Aabb::around([x, y], [0.07, 0.14])));
    for _ in 0..30 {
        w.set_solids([floor(), hero(0.0, -0.65 + 0.14 + 1e-4)]);
        w.step(DT);
    }
    let mut highest = f64::MIN;
    for _ in 0..30 {
        w.set_solids([floor(), hero(-0.3, -0.8 + 0.14 + 1e-4)]);
        w.step(DT);
        highest = highest.max(w.pose(b).unwrap().0[1]);
    }
    assert!(highest < -0.725 + 0.01, "ящик подбросило: {highest}");
}

#[test]
fn falling_box_reports_one_hard_touch_and_rests_quietly() {
    let mut w = Physics::new(9.3);
    // Падает с высоты 0,8: о пол примерно со скоростью sqrt(2·9,3·0,8) ≈ 3,9.
    let metal = BodyDesc {
        material: Material::Metal,
        bounce: 0.0,
        ..BodyDesc::default()
    };
    let b = w.add([0.0, 0.0], 0.0, [0.0, 0.0], &metal);
    let mut touches = Vec::new();
    for _ in 0..180 {
        w.set_solids([floor()]);
        w.step(DT);
        touches.extend(w.take_touches());
    }
    let begins: Vec<&Touch> = touches.iter().filter(|t| t.begin).collect();
    assert!(!begins.is_empty(), "касание пола");
    let first = begins[0].seen_by(Toucher::Body(b)).unwrap();
    assert_eq!(first.b, Toucher::Solid(1));
    assert!((3.2..4.6).contains(&first.speed), "{first:?}");
    assert!(first.toward[0] > 3.0 && first.toward[1] < 1e-6, "{first:?}");
    assert!(first.normal[1] < -0.9, "к полу — вниз: {first:?}");
    assert!((first.at[1] - -0.8).abs() < 0.03, "{first:?}");
    assert_eq!(first.materials, [Material::Metal, Material::Stone]);
    assert_eq!(first.louder(), Material::Metal);
    // Лежит — новых сильных касаний нет.
    let hard = begins.iter().filter(|t| t.speed > 0.5).count();
    assert_eq!(hard, 1, "{begins:?}");
}

#[test]
fn falling_box_hits_what_is_under_it_but_a_runner_does_not_hit_the_box() {
    let mut w = Physics::new(9.3);
    let b = w.add([0.0, 0.3], 0.0, [0.0, 0.0], &BodyDesc::default());
    let enemy = Collider::solid(Aabb::around([0.0, -0.66], [0.07, 0.14]));
    let mut hit = None;
    for _ in 0..120 {
        w.set_solids([floor(), (7, enemy)]);
        w.step(DT);
        for t in w.take_touches() {
            if let Some(t) = t.seen_by(Toucher::Solid(7))
                && t.begin
                && t.b == Toucher::Body(b)
            {
                hit.get_or_insert(t);
            }
        }
    }
    let hit = hit.expect("ящик упал на врага");
    assert!(hit.toward[1] > 2.0 && hit.toward[0] < 1e-6, "{hit:?}");
    // Бегущий в лежащий ящик: ящик к нему не летит.
    let mut w = Physics::new(9.3);
    let b = w.add([0.5, -0.725], 0.0, [0.0, 0.0], &BodyDesc::default());
    for _ in 0..30 {
        w.set_solids([floor()]);
        w.step(DT);
    }
    w.take_touches();
    let mut x = 0.0;
    let mut seen = Vec::new();
    for _ in 0..40 {
        x += 3.0 * DT;
        let runner = Collider::solid(Aabb::around([x, -0.66], [0.07, 0.14]));
        w.set_solids([floor(), (7, runner)]);
        w.step(DT);
        seen.extend(
            w.take_touches()
                .into_iter()
                .filter_map(|t| t.seen_by(Toucher::Solid(7)))
                .filter(|t| t.begin && t.b == Toucher::Body(b)),
        );
    }
    assert!(!seen.is_empty(), "коснулся ящика");
    assert!(
        seen.iter().all(|t| t.toward[1] < 0.3),
        "ящик сам не летел: {seen:?}"
    );
}

#[test]
fn ghost_body_falls_through_the_level_layer_it_ignores() {
    // 9.6а: тело в своём слое, который не сталкивается с полом, проваливается; обычное
    // стоит. Мир персонажа — только то, с чем встречается его слой.
    let ghost_layer = 1 << crate::layer::FIRST_CUSTOM;
    let mut w = Physics::new(9.3);
    let plain = w.add([0.0, 0.0], 0.0, [0.0, 0.0], &BodyDesc::default());
    let ghost = w.add(
        [0.5, 0.0],
        0.0,
        [0.0, 0.0],
        &BodyDesc {
            layer: ghost_layer,
            mask: crate::layer::ALL & !crate::layer::LEVEL,
            ..BodyDesc::default()
        },
    );
    for _ in 0..90 {
        w.set_solids([floor()]);
        w.step(DT);
    }
    assert!(w.pose(plain).unwrap().0[1] > -0.8, "обычное стоит");
    assert!(w.pose(ghost).unwrap().0[1] < -1.0, "призрак провалился");
    let s = w.surfaces(&[plain, ghost], 10);
    assert_eq!(
        (s[1].layer, s[1].mask & crate::layer::LEVEL),
        (ghost_layer, 0)
    );
    let mut space = crate::Space::of(&[floor().1]);
    space.extend(s);
    let hero = (crate::layer::HERO, crate::layer::ALL);
    assert_eq!(space.meeting(hero.0, hero.1).len(), 3);
    let ghost_eye = (ghost_layer, crate::layer::ALL & !crate::layer::LEVEL);
    assert_eq!(
        space.meeting(ghost_eye.0, ghost_eye.1).len(),
        2,
        "призраку пол не мешает"
    );
}

#[test]
fn fields_blow_lift_and_attract() {
    // 9.6б: ветер гонит ящик, в невесомости ящик не падает, магнит тянет только железо.
    let area = Aabb {
        min: [-2.0, -1.0],
        max: [2.0, 1.0],
    };
    let mut w = Physics::new(9.3);
    let b = w.add([0.0, -0.725], 0.0, [0.0, 0.0], &BodyDesc::default());
    let wind = Field {
        wind: [1.5, 0.0],
        ..Field::default()
    };
    for _ in 0..60 {
        w.set_solids([floor()]);
        w.field(area, &wind, DT);
        w.step(DT);
    }
    assert!(
        w.pose(b).unwrap().0[0] > 0.2,
        "ветер сдвинул ящик: {:?}",
        w.pose(b)
    );
    let mut w = Physics::new(9.3);
    let b = w.add([0.0, 0.5], 0.0, [0.0, 0.0], &BodyDesc::default());
    let still = Field {
        gravity: 0.0,
        ..Field::default()
    };
    for _ in 0..60 {
        w.field(area, &still, DT);
        w.step(DT);
    }
    assert!(
        (w.pose(b).unwrap().0[1] - 0.5).abs() < 0.01,
        "{:?}",
        w.pose(b)
    );
    let mut w = Physics::new(9.3);
    let iron = w.add(
        [0.5, -0.725],
        0.0,
        [0.0, 0.0],
        &BodyDesc {
            material: Material::Metal,
            ..BodyDesc::default()
        },
    );
    let wood = w.add([-0.5, -0.725], 0.0, [0.0, 0.0], &BodyDesc::default());
    let magnet = Field {
        magnet: 20.0,
        ..Field::default()
    };
    for _ in 0..120 {
        w.set_solids([floor()]);
        w.field(area, &magnet, DT);
        w.step(DT);
    }
    let at = w.pose(iron).unwrap().0;
    assert!(at[1] > -0.4, "магнит поднял железо: {at:?}");
    assert!(w.pose(wood).unwrap().0[1] < -0.7, "дерево лежит");
}

#[test]
fn ccd_rules_fast_ball_and_thin_walls() {
    // 9.7, правила CCD. Тонкую неподвижную стену уровня быстрый мяч не пролетает.
    // Едущую (кинематическую) — пролетает, если он не «пуля»: так и задумано, см.
    // `Physics::add`.
    let ball = |bullet| BodyDesc {
        size: [0.03, 0.03],
        shape: BodyShape::Ball,
        gravity: 0.0,
        bullet,
        ..BodyDesc::default()
    };
    let wall_at = |x: f64| {
        (
            7,
            Collider::solid(Aabb {
                min: [x, -0.5],
                max: [x + 0.01, 0.5],
            }),
        )
    };
    let fly = |bullet, moving: bool| {
        let mut w = Physics::new(9.3);
        let b = w.add([0.0, 0.0], 0.0, [40.0, 0.0], &ball(bullet));
        for i in 0..30 {
            let x = if moving { 1.0 + 0.001 * i as f64 } else { 1.0 };
            w.set_solids([wall_at(x)]);
            w.step(DT);
        }
        w.pose(b).unwrap().0[0]
    };
    assert!(fly(false, false) < 1.0, "сквозь неподвижную стену");
    assert!(fly(true, false) < 1.0);
    assert!(fly(true, true) < 1.0, "пуля сквозь едущую стену");
    assert!(
        fly(false, true) > 1.0,
        "правило поменялось — обнови описание"
    );
}

#[test]
fn debug_view_shows_box_floor_and_touch() {
    use crate::debug_view::DebugKind;
    let mut w = Physics::new(9.3);
    w.add([0.0, -0.7], 0.0, [0.0, 0.0], &BodyDesc::default());
    for _ in 0..10 {
        w.set_solids([floor()]);
        w.step(DT);
    }
    let view = w.debug_lines(0.05);
    // Ящик — 4 стороны, пол — 4 стороны, плюс касание.
    assert_eq!(view.count(DebugKind::Moving), 4, "{view:?}");
    assert_eq!(view.count(DebugKind::Fixed), 4, "{view:?}");
    assert!(view.count(DebugKind::Contact) > 0);
    assert_eq!(view.dropped, 0);
}

#[test]
fn wood_floats_stone_sinks_and_the_flow_carries() {
    // Бассейн: вода до y = 0 над полом (−0,8), течение вправо 0,3 выше −0,4.
    let water =
        |q: [f64; 2]| (q[1] < 0.0).then_some((0.0, [if q[1] > -0.4 { 0.3 } else { 0.0 }, 0.0]));
    let mut w = Physics::new(9.3);
    let wood = w.add([0.0, -0.5], 20.0, [0.0, 0.0], &BodyDesc::default());
    let stone = w.add(
        [1.0, -0.3],
        0.0,
        [0.0, 0.0],
        &BodyDesc {
            density: Material::Stone.density(),
            material: Material::Stone,
            ..BodyDesc::default()
        },
    );
    for _ in 0..360 {
        w.set_solids([floor()]);
        assert!(w.float(&water, DT) <= 2);
        w.step(DT);
    }
    // Дерево всплыло и сидит в воде на ~0,6 своей площади (середина чуть ниже уровня).
    let (at, angle) = w.pose(wood).unwrap();
    assert!((at[1] + 0.015).abs() < 0.03, "дерево: {at:?}");
    assert!(
        w.velocity(wood).unwrap()[1].abs() < 0.05,
        "{:?} {at:?} {angle}",
        w.velocity(wood)
    );
    // Плывёт по течению и не крутится: квадрат такой плотности лежит на воде углом.
    assert!(at[0] > 0.5, "течение не несёт: {at:?}");
    assert!((angle.rem_euclid(90.0) - 45.0).abs() < 5.0, "угол {angle}");
    assert!(w.velocity(wood).unwrap()[0] > 0.25);
    // Камень лёг на дно.
    let (s, _) = w.pose(stone).unwrap();
    assert!((s[1] - (-0.8 + 0.075)).abs() < 0.02, "камень: {s:?}");
}

/// Поверхность одинакова до бита: посчитанная заново и взятая с прошлого шага.
fn same_surface(a: &Surface, b: &Surface) -> bool {
    let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    a.id == b.id
        && a.pose == b.pose
        && std::sync::Arc::ptr_eq(&a.shape.0, &b.shape.0)
        && bits(&[a.aabb.min[0], a.aabb.min[1], a.aabb.max[0], a.aabb.max[1]])
            == bits(&[b.aabb.min[0], b.aabb.min[1], b.aabb.max[0], b.aabb.max[1]])
        && bits(&[a.moved[0], a.moved[1], a.turned, a.center[0], a.center[1]])
            == bits(&[b.moved[0], b.moved[1], b.turned, b.center[0], b.center[1]])
        && (a.oneway, a.slope, a.pushable, a.layer, a.mask)
            == (b.oneway, b.slope, b.pushable, b.layer, b.mask)
}

#[test]
fn sleeping_surfaces_from_the_last_step_are_the_same() {
    // Куча ящиков падает, засыпает, её будит взрыв, одно тело переносят: на каждом шаге
    // поверхности с прошлого шага у спящих те же, что посчитанные заново.
    let mut w = Physics::new(9.3);
    let ids: Vec<BodyId> = (0..30)
        .map(|k| {
            let at = [-0.6 + 0.2 * (k % 6) as f64, -0.5 + 0.2 * (k / 6) as f64];
            w.add(at, 7.0 * k as f64, [0.0, 0.0], &boxy(0.15))
        })
        .collect();
    let mut cached = Vec::new();
    let mut reused = 0;
    for step in 0..900 {
        w.set_solids([floor()]);
        if step == 500 {
            w.blast([0.0, -0.7], 0.6, 3.0);
        }
        if step == 700 {
            w.set_place(ids[3], [1.5, -0.5], 30.0);
        }
        w.step(DT);
        w.refresh_surfaces(&ids, 100, &mut cached);
        let fresh = w.surfaces(&ids, 100);
        assert_eq!(cached.len(), fresh.len(), "шаг {step}");
        for (a, b) in cached.iter().zip(&fresh) {
            assert!(same_surface(a, b), "шаг {step}: тело {}", a.id);
        }
        reused += ids.iter().filter(|id| w.is_sleeping(**id)).count();
    }
    assert!(reused > 1000, "куча засыпала: {reused}");
}
