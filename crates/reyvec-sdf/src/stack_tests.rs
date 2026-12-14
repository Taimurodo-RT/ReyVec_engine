//! Стопка правок [`Shape3::Stack`] (IsoClay, С.1): равна своему дереву по расстоянию,
//! программе для видеокарты, границам и записи в файл.

use glam::Vec3;

use crate::shape3d::{Edit, EditOp, Shape3, compile_with};

/// Маленький повторяемый генератор.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }

    fn point(&mut self, r: f32) -> Vec3 {
        Vec3::new(self.range(-r, r), self.range(-r, r), self.range(-r, r))
    }
}

fn primitive(rng: &mut Rng) -> Shape3 {
    let s = match (rng.next() * 5.0) as u32 {
        0 => Shape3::Sphere {
            radius: rng.range(0.1, 0.5),
        },
        1 => Shape3::Box {
            size: [
                rng.range(0.1, 0.8),
                rng.range(0.1, 0.8),
                rng.range(0.1, 0.8),
            ],
            round: rng.range(0.0, 0.05),
        },
        2 => Shape3::Capsule {
            height: rng.range(0.1, 0.6),
            radius: rng.range(0.05, 0.2),
        },
        3 => Shape3::Cylinder {
            height: rng.range(0.1, 0.6),
            radius: rng.range(0.05, 0.3),
            round: 0.0,
        },
        _ => Shape3::Torus {
            radius: rng.range(0.15, 0.4),
            thickness: rng.range(0.03, 0.1),
        },
    };
    let at = rng.point(0.5).to_array();
    let turn = [rng.range(0.0, 90.0), rng.range(0.0, 90.0), 0.0];
    s.placed(at, turn)
}

fn random_stack(rng: &mut Rng) -> Vec<Edit> {
    let n = 2 + (rng.next() * 11.0) as usize;
    (0..n)
        .map(|k| {
            let op = match (rng.next() * 4.0) as u32 {
                0 => EditOp::Cut,
                1 => EditOp::Keep,
                _ => EditOp::Add,
            };
            let smooth = if rng.next() < 0.5 {
                0.0
            } else {
                rng.range(0.01, 0.1)
            };
            let mut e = Edit::with(op, smooth, primitive(rng));
            e.id = k as u32 + 1;
            e.hidden = rng.next() < 0.1;
            e
        })
        .collect()
}

#[test]
fn stack_equals_its_tree_and_program_in_100k_points() {
    let mut rng = Rng(12345);
    let mut checked = 0;
    let mut stacks = 0;
    while checked < 100_000 {
        let edits = random_stack(&mut rng);
        let Some(tree) = Shape3::stack_tree(&edits) else {
            continue;
        };
        stacks += 1;
        let stack = Shape3::Stack { edits };
        let plain = compile_with(&stack, false).unwrap();
        let bounded = compile_with(&stack, true).unwrap();
        for _ in 0..500 {
            let p = rng.point(1.0);
            let want = tree.distance(p);
            let got = stack.distance(p);
            assert!(
                (want - got).abs() < 1e-5,
                "по дереву {want}, по стопке {got}"
            );
            let gpu = plain.distance(p).0;
            assert!(
                (want - gpu).abs() < 1e-4,
                "по дереву {want}, программа {gpu}"
            );
            let gpu = bounded.distance(p).0;
            assert!(
                (want - gpu).abs() < 1e-4,
                "по дереву {want}, программа {gpu}"
            );
            checked += 1;
        }
    }
    assert!(stacks >= 100);
}

#[test]
fn stack_bounds_hold_the_shape() {
    let mut rng = Rng(777);
    for _ in 0..200 {
        let edits = random_stack(&mut rng);
        let stack = Shape3::Stack { edits };
        let (Some((lo, hi)), Some((c, r))) = (stack.bounds_box(), stack.bounds()) else {
            continue;
        };
        for _ in 0..300 {
            let p = rng.point(1.2);
            if stack.distance(p) < 0.0 {
                assert!(p.cmpge(lo - 1e-4).all() && p.cmple(hi + 1e-4).all());
                assert!((p - c).length() <= r + 1e-4);
            }
        }
    }
}

#[test]
fn hidden_and_leading_cuts_do_not_count() {
    let ball = Shape3::Sphere { radius: 0.5 };
    let cut = Edit::with(EditOp::Cut, 0.0, Shape3::Sphere { radius: 0.2 });
    let mut hidden = Edit::add(Shape3::Sphere { radius: 2.0 });
    hidden.hidden = true;
    let stack = Shape3::Stack {
        edits: vec![cut.clone(), Edit::add(ball.clone()), hidden],
    };
    let p = Vec3::new(0.0, 0.0, 0.0);
    assert!((stack.distance(p) - ball.distance(p)).abs() < 1e-6);
    // Пустая стопка в программу не собирается.
    let empty = Shape3::Stack { edits: vec![cut] };
    assert!(compile_with(&empty, true).is_err());
    assert_eq!(empty.distance(p), f32::MAX);
}

#[test]
fn stack_reads_from_text_with_defaults() {
    let text = r#"Stack(edits: [
        (shape: Sphere(radius: 0.5)),
        (id: 7, name: "дыра", op: Cut, smooth: 0.05, shape: Move(at: (0.4, 0.0, 0.0), shape: Sphere(radius: 0.2))),
        (op: Keep, hidden: true, shape: Box(size: (1.0, 1.0, 1.0))),
    ])"#;
    let shape: Shape3 = ron::from_str(text).unwrap();
    let Shape3::Stack { edits } = &shape else {
        panic!("{shape:?}")
    };
    assert_eq!(edits[0].op, EditOp::Add);
    assert_eq!((edits[1].id, edits[1].name.as_str()), (7, "дыра"));
    assert!(edits[2].hidden);
    // Запись и чтение дают то же самое; пустые поля не пишутся.
    let back = ron::to_string(&shape).unwrap();
    assert!(
        !back.contains("hidden:false") && !back.contains("id:0"),
        "{back}"
    );
    assert_eq!(ron::from_str::<Shape3>(&back).unwrap(), shape);
}

#[test]
fn long_stack_needs_no_deep_recursion() {
    // 3 000 правок: расстояние и границы считаются без рекурсии по стопке (поток с
    // маленьким стеком не падает), программа больше предела слов — честная ошибка.
    let edits: Vec<Edit> = (0..3000)
        .map(|k| {
            let a = k as f32 * 0.01;
            Edit::with(
                EditOp::Add,
                0.01,
                Shape3::Sphere { radius: 0.05 }.at([a.cos(), a * 0.01, a.sin()]),
            )
        })
        .collect();
    let stack = Shape3::Stack { edits };
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let d = stack.distance(Vec3::new(1.0, 0.0, 0.0));
            let b = stack.bounds_box().unwrap();
            let s = stack.bounds().unwrap();
            let program = compile_with(&stack, true);
            (d, b, s, program.is_err())
        })
        .unwrap();
    let (d, (lo, hi), _, too_long) = handle.join().unwrap();
    assert!(d < 0.0);
    assert!(lo.x < -0.9 && hi.x > 0.9);
    assert!(too_long);
}

#[test]
fn model_file_v2_with_style_and_ids() {
    use crate::shape_model::{ModelFile, ModelStyle};
    let v2 = r#"(format: "reyvec-shape", version: 2, style: Faceted, next_id: 3,
        shape: Stack(edits: [(id: 1, shape: Box(size: (1, 1, 1))),
                             (id: 2, op: Cut, shape: Sphere(radius: 0.6))]))"#;
    let file = ModelFile::parse(v2).unwrap();
    assert_eq!((file.style, file.next_id), (ModelStyle::Faceted, 3));
    // Старый файл читается как раньше: стиль гладкий, номера не выданы.
    let v1 = r#"(format: "reyvec-shape", version: 1, shape: Sphere(radius: 1))"#;
    let file = ModelFile::parse(v1).unwrap();
    assert_eq!((file.style, file.next_id), (ModelStyle::Smooth, 0));
    let v3 = r#"(format: "reyvec-shape", version: 3, shape: Sphere(radius: 1))"#;
    assert!(ModelFile::parse(v3).is_err());
}

#[test]
fn hard_add_stack_splits_into_parts_like_a_union() {
    use crate::shape3d::compile_parts;
    // 100 сгустков по 10 шаров (внутри сгустка плавный шов): одной программой не
    // помещается (~21 слово на шар), деталями — да, и поле деталей равно полю стопки.
    let edits: Vec<Edit> = (0..100)
        .map(|k| {
            let x = (k % 10) as f32 * 0.4;
            let z = (k / 10) as f32 * 0.4;
            let cluster = Shape3::Union {
                shapes: (0..10)
                    .map(|j| {
                        Shape3::Sphere { radius: 0.05 }
                            .placed([j as f32 * 0.03, 0.0, 0.0], [0.0; 3])
                    })
                    .collect(),
                smooth: 0.01,
            };
            let mut e = Edit::add(cluster.placed([x, 0.0, z], [0.0; 3]));
            e.id = k + 1;
            e
        })
        .collect();
    let stack = Shape3::Stack {
        edits: edits.clone(),
    };
    assert!(
        crate::shape3d::compile(&stack).is_err(),
        "целиком не помещается"
    );
    let parts = compile_parts(&stack).expect("деталями помещается");
    assert!(parts.len() > 1);
    let mut rng = Rng(99);
    for _ in 0..2000 {
        let p = Vec3::new(
            rng.range(-0.2, 4.2),
            rng.range(-0.2, 0.2),
            rng.range(-0.2, 2.2),
        );
        let want = stack.distance(p);
        let got = parts
            .iter()
            .map(|q| q.distance(p).0)
            .fold(f32::MAX, f32::min);
        assert!((want - got).abs() < 1e-4, "{want} и {got}");
    }
    // Начало со швом и вырезом — одна деталь, хвост из жёстких добавлений — по детали на
    // правку; поле то же.
    let mut mixed = edits;
    mixed[5].smooth = 0.01;
    mixed[7].op = EditOp::Cut;
    let mixed = Shape3::Stack { edits: mixed };
    let parts = compile_parts(&mixed).expect("деталями помещается");
    assert!(parts.len() >= 90, "{}", parts.len());
    for _ in 0..2000 {
        let p = Vec3::new(
            rng.range(-0.2, 4.2),
            rng.range(-0.2, 0.2),
            rng.range(-0.2, 4.2),
        );
        let want = mixed.distance(p);
        let got = parts
            .iter()
            .map(|q| q.distance(p).0)
            .fold(f32::MAX, f32::min);
        assert!((want - got).abs() < 1e-4, "{want} и {got}");
    }
    // Вырез в конце — делить нельзя, одна деталь.
    let mut tail_cut: Vec<Edit> = (0..20)
        .map(|k| {
            Edit::add(Shape3::Sphere { radius: 0.05 }.placed([k as f32 * 0.2, 0.0, 0.0], [0.0; 3]))
        })
        .collect();
    tail_cut.push(Edit::with(EditOp::Cut, 0.0, Shape3::Sphere { radius: 0.1 }));
    assert_eq!(
        compile_parts(&Shape3::Stack { edits: tail_cut })
            .unwrap()
            .len(),
        1
    );
}
