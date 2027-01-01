//! Проверки `reyvec_sdf::shape_mesh` на сценах «3D» из файла (переехали из `reyvec-sdf` в
//! шаге Д.7в: файл сцены 3D теперь здесь).

use glam::Vec3;
use reyvec_sdf::shape_mesh::*;
use reyvec_sdf::shape3d::{Program, Shape3, compile};

use std::collections::HashMap;

fn mesh(shape: &Shape3) -> (Program, ShapeMesh) {
    let program = compile(shape).unwrap();
    let mesh = mesh_program(&program, &MeshSettings::default()).expect("сетка");
    (program, mesh)
}

/// Каждое ребро сетки (по месту вершин) — у двух треугольников с встречным обходом: сетка замкнута и
/// смотрит наружу одинаково.
fn assert_closed(mesh: &ShapeMesh) {
    // Вершины на острых рёбрах поделены по нормалям: рёбра сравниваются по месту.
    let key = |i: u32| mesh.positions[i as usize].to_array().map(f32::to_bits);
    let mut edges: HashMap<([u32; 3], [u32; 3]), i32> = HashMap::new();
    for t in mesh.indices.chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (key(a), key(b));
            *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
        }
    }
    let open = edges.values().filter(|&&v| v != 0).count();
    assert_eq!(open, 0, "незамкнутых или вывернутых рёбер {open}");
}

/// Треугольники смотрят туда же, куда нормали их вершин (почти все).
fn assert_facing(mesh: &ShapeMesh) {
    let wrong = mesh
        .indices
        .chunks_exact(3)
        .filter(|t| {
            let [a, b, c] = [0, 1, 2].map(|k| mesh.positions[t[k] as usize]);
            let n: Vec3 = [0, 1, 2].map(|k| mesh.normals[t[k] as usize]).iter().sum();
            (b - a).cross(c - a).dot(n) < 0.0
        })
        .count();
    // На остром ребре наискосок к сетке нормаль вершины — нормаль одной из граней, и
    // крошечный треугольник вдоль ребра может смотреть «не туда» по ней, не будучи
    // вывернутым (замкнутость с обходом проверяет `assert_closed`). Таких — единицы.
    let total = mesh.indices.len() / 3;
    assert!(
        wrong * 500 <= total,
        "треугольников лицом внутрь {wrong} из {total}"
    );
}

fn check(shape: Shape3) -> ShapeMesh {
    let (program, mesh) = mesh(&shape);
    let error = mesh.max_error(&program);
    assert!(
        error <= 0.5 * mesh.cell,
        "ошибка {error} больше половины клетки {} у {shape:?}",
        mesh.cell
    );
    assert_facing(&mesh);
    mesh
}

#[test]
fn simple_shapes_are_close_and_closed() {
    for shape in [
        Shape3::Sphere { radius: 0.3 },
        Shape3::Box {
            size: [0.5, 1.2, 0.4],
            round: 0.0,
        },
        Shape3::Box {
            size: [0.4, 0.4, 0.4],
            round: 0.02,
        },
        Shape3::Cylinder {
            height: 0.9,
            radius: 0.28,
            round: 0.03,
        },
        Shape3::Capsule {
            height: 3.6,
            radius: 0.12,
        },
        Shape3::Torus {
            radius: 0.5,
            thickness: 0.1,
        },
    ] {
        assert_closed(&check(shape));
    }
}

#[test]
fn operations_and_turns_are_close() {
    let turned = Shape3::Box {
        size: [0.6, 0.3, 0.2],
        round: 0.0,
    }
    .placed([0.1, 0.2, -0.1], [20.0, 35.0, -15.0]);
    let cut = Shape3::Subtract {
        base: Box::new(Shape3::Box {
            size: [0.6, 0.6, 0.6],
            round: 0.0,
        }),
        cut: vec![Shape3::Cylinder {
            height: 1.0,
            radius: 0.2,
            round: 0.0,
        }],
        smooth: 0.0,
    };
    let blend = Shape3::Union {
        shapes: vec![
            Shape3::Sphere { radius: 0.25 },
            Shape3::Sphere { radius: 0.2 }.at([0.3, 0.0, 0.0]),
        ],
        smooth: 0.1,
    };
    for shape in [turned, cut, blend] {
        assert_closed(&check(shape));
    }
}

/// У коробки острые углы и рёбра: вершины встают точно в углы, а не срезают их.
#[test]
fn box_corners_stay_sharp() {
    let half = Vec3::new(0.25, 0.6, 0.2);
    let (_, mesh) = mesh(&Shape3::Box {
        size: (half * 2.0).to_array(),
        round: 0.0,
    });
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                let corner = half * Vec3::new(sx, sy, sz);
                let nearest = mesh
                    .positions
                    .iter()
                    .map(|p| p.distance(corner))
                    .fold(f32::MAX, f32::min);
                assert!(
                    nearest < 0.1 * mesh.cell,
                    "угол {corner} срезан: ближайшая вершина в {nearest}"
                );
            }
        }
    }
}

/// Упрощение: у коробки без скруглений остаётся по паре треугольников на стенку, у
/// цилиндра со скруглениями — немного; сетки завода в кадре — меньше миллиона.
#[test]
fn simplified_meshes_are_small() {
    let (_, plain) = mesh(&Shape3::Box {
        size: [0.5, 1.2, 0.4],
        round: 0.0,
    });
    assert!(
        plain.triangle_count() <= 24,
        "коробка: {}",
        plain.triangle_count()
    );
    let (_, barrel) = mesh(&Shape3::Cylinder {
        height: 0.9,
        radius: 0.28,
        round: 0.03,
    });
    assert!(
        barrel.triangle_count() <= 1500,
        "бочка: {}",
        barrel.triangle_count()
    );
}

/// Материал вершин — материал ближайшей части.
#[test]
fn vertices_carry_materials() {
    let shape = Shape3::Union {
        shapes: vec![
            Shape3::Box {
                size: [1.0, 0.2, 0.4],
                round: 0.0,
            }
            .paint(3),
            Shape3::Sphere { radius: 0.2 }.at([0.0, 0.3, 0.0]).paint(5),
        ],
        smooth: 0.0,
    };
    let (_, mesh) = mesh(&shape);
    assert!(mesh.materials.contains(&3) && mesh.materials.contains(&5));
    assert!(mesh.materials.iter().all(|&m| m == 3 || m == 5));
}

/// Пол и поле уровня бесконечны: сетки нет.
#[test]
fn infinite_shapes_have_no_mesh() {
    let floor = compile(&Shape3::Plane {
        normal: [0.0, 1.0, 0.0],
        offset: 0.0,
    })
    .unwrap();
    assert!(mesh_program(&floor, &MeshSettings::default()).is_none());
}

/// Одинаковые формы в разных местах — одна сетка, и поставленная на место она лежит на
/// поверхности формы в мире.
#[test]
fn copies_share_one_mesh() {
    let part = || {
        Shape3::Cylinder {
            height: 0.9,
            radius: 0.28,
            round: 0.03,
        }
        .paint(2)
    };
    let shapes = vec![
        part().placed([1.0, 0.45, -2.0], [0.0, 30.0, 0.0]).paint(2),
        part().placed([-3.0, 0.45, 4.0], [10.0, 0.0, 0.0]).paint(2),
        part().at([0.0, 0.0, 0.0]).at([5.0, 1.0, 0.0]),
    ];
    let scene = mesh_shapes(&shapes, &MeshSettings::default());
    assert_eq!(scene.unique, 1);
    for (shape, instance) in shapes.iter().zip(&scene.instances) {
        let instance = instance.as_ref().expect("сетка");
        let world = compile(shape).unwrap();
        let error = instance
            .mesh
            .positions
            .iter()
            .map(|&p| world.distance(instance.place.apply(p)).0.abs())
            .fold(0.0, f32::max);
        assert!(error <= 0.5 * instance.mesh.cell, "ошибка на месте {error}");
    }
}

/// Пропущенные формы (меняющиеся во времени, 8.20е) остаются без сетки, остальные — нет.
#[test]
fn skipped_shapes_get_no_mesh() {
    let shapes = [
        Shape3::Sphere { radius: 0.5 },
        Shape3::Sphere { radius: 0.4 }.at([2.0, 0.0, 0.0]),
    ];
    let meshes = mesh_shapes_except(&shapes, &MeshSettings::default(), &[true, false]);
    assert!(meshes.instances[0].is_none());
    assert!(meshes.instances[1].is_some());
    assert_eq!(meshes.unique, 1);
}

/// Все разные формы сцены завода превращаются в сетки рядом с формой. Сколько их и
/// за сколько — в выводе теста (`--nocapture`).
#[test]
fn factory_shapes_mesh() {
    let text = include_str!("../../../../scenes/3d/factory.rspace");
    let scene = crate::SpaceScene::parse_in(
        text,
        Some(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/3d"
        ))),
    )
    .unwrap();
    let frame = scene.frame(0.0);
    let started = std::time::Instant::now();
    let meshes = mesh_shapes(&frame.shapes, &MeshSettings::default());
    let took = started.elapsed();
    let with = meshes.instances.iter().flatten().count();
    let drawn: usize = meshes
        .instances
        .iter()
        .flatten()
        .map(|i| i.mesh.triangle_count())
        .sum();
    eprintln!(
        "завод: форм {}, с сеткой {with}, разных сеток {}, треугольников {}, в кадре {drawn}, {:.0} мс",
        frame.shapes.len(),
        meshes.unique,
        meshes.triangles,
        took.as_secs_f64() * 1000.0
    );
    assert!(drawn < 1_000_000, "треугольников в кадре {drawn}");
    // Всё, кроме пола, получает сетку; станков, ящиков и конвейеров много одинаковых.
    assert_eq!(with + 1, frame.shapes.len());
    assert!(meshes.unique * 10 < with, "разных сеток {}", meshes.unique);
    for (shape, instance) in frame.shapes.iter().zip(&meshes.instances) {
        let Some(instance) = instance else { continue };
        let world = compile(shape).unwrap();
        let error = instance
            .mesh
            .positions
            .iter()
            .map(|&p| world.distance(instance.place.apply(p)).0.abs())
            .fold(0.0, f32::max);
        assert!(
            error <= 0.5 * instance.mesh.cell,
            "ошибка {error} у {shape:?}"
        );
    }
}

/// Постройка на всех ядрах даёт ровно те же сетки и номера, что постройка по одной
/// ([`MeshCache`]): разные формы, повторы, пропуски и бесконечный пол.
#[test]
fn parallel_meshes_match_one_by_one() {
    let shapes = vec![
        Shape3::Sphere { radius: 0.5 },
        Shape3::Plane {
            normal: [0.0, 1.0, 0.0],
            offset: 0.0,
        },
        Shape3::Cylinder {
            height: 0.9,
            radius: 0.28,
            round: 0.03,
        }
        .at([1.0, 0.0, 0.0]),
        Shape3::Sphere { radius: 0.5 }.at([3.0, 0.0, 0.0]),
        Shape3::Sphere { radius: 0.3 }.at([0.0, 2.0, 0.0]),
        Shape3::Cylinder {
            height: 0.9,
            radius: 0.28,
            round: 0.03,
        }
        .placed([-2.0, 0.0, 0.0], [0.0, 45.0, 0.0]),
    ];
    let skip = [false, false, false, false, true, false];
    let settings = MeshSettings::default();
    let together = mesh_shapes_except(&shapes, &settings, &skip);
    let mut cache = MeshCache::new(settings);
    let alone: Vec<_> = shapes
        .iter()
        .zip(skip)
        .map(|(s, skip)| if skip { None } else { cache.get(s).unwrap() })
        .collect();
    assert_eq!(together.unique, cache.len());
    assert_eq!(together.triangles, cache.triangle_count());
    for (a, b) in together.instances.iter().zip(&alone) {
        match (a, b) {
            (None, None) => {}
            (Some(a), Some(b)) => {
                assert_eq!(a.index, b.index);
                assert_eq!(a.mesh.positions, b.mesh.positions);
                assert_eq!(a.mesh.indices, b.mesh.indices);
                assert_eq!(a.place.apply(Vec3::ONE), b.place.apply(Vec3::ONE));
            }
            _ => panic!("сетка есть только в одной постройке"),
        }
    }
}

/// Тр.4б: у большой формы клетка сетки крупнее обычной, и прут толщиной 1 см проходит
/// между узлами — `loses_detail` это видит; та же форма без прута деталей не теряет.
#[test]
fn big_shape_with_thin_rod_loses_detail() {
    let big = Shape3::Box {
        size: [30.0, 10.0, 30.0],
        round: 0.0,
    };
    let rod = Shape3::Move {
        at: [0.0, 8.0, 0.0],
        turn: [0.0, 0.0, 0.0],
        scale: 1.0,
        shape: Box::new(Shape3::Box {
            size: [0.01, 6.0, 0.01],
            round: 0.0,
        }),
    };
    let settings = MeshSettings::default();
    let plain = compile(&big).unwrap();
    assert!(!loses_detail(&plain, &settings), "гладкая коробка");
    let with_rod = compile(&Shape3::Union {
        smooth: 0.0,
        shapes: vec![big, rod],
    })
    .unwrap();
    assert!(loses_detail(&with_rod, &settings), "прут между узлами");
}

/// Упрощение не тянет треугольники через границу материалов (белые «шипы» на стенах
/// домов, 2027-01-01), а рёбра с концами разного материала делятся мельче клетки
/// (`mesh_borders`, Тр.4в): в среднем такое ребро не длиннее полклетки, самое длинное —
/// двух. До правок — до 35 клеток.
#[test]
fn simplify_keeps_material_borders_fine() {
    let text = include_str!("../../../../scenes/3d/houses.rspace");
    let scene = crate::space_file::SpaceScene::parse_in(
        text,
        Some(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/3d"
        ))),
    )
    .expect("сцена");
    let names: Vec<&str> = scene.objects().iter().map(|o| o.name.as_str()).collect();
    let i = names
        .iter()
        .position(|n| *n == "дом 1: окно 1.1")
        .expect("окно");
    let shape = &scene.frame(0.0).shapes[i];
    let (program, m) = mesh(&split_rigid(shape).1);
    let _ = program;
    let (mut longest, mut sum, mut count) = (0.0f32, 0.0f32, 0usize);
    for t in m.indices.chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (a as usize, b as usize);
            if m.materials[a] != m.materials[b] {
                let e = m.positions[a].distance(m.positions[b]);
                longest = longest.max(e);
                sum += e;
                count += 1;
            }
        }
    }
    let mean = sum / count.max(1) as f32;
    eprintln!(
        "рёбер через границу {count}, в среднем {:.2} клетки, самое длинное {:.2}",
        mean / m.cell,
        longest / m.cell
    );
    assert!(longest <= 2.0 * m.cell, "ребро через границу {longest}");
    assert!(
        mean <= 0.5 * m.cell,
        "в среднем {mean} при клетке {}",
        m.cell
    );
}
