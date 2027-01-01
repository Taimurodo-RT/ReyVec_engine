use std::collections::{BTreeSet, HashMap};

use super::*;
use crate::shape3d::{Shape3, compile};

/// Коробка со скруглёнными углами, шар сбоку и сквозная дыра цилиндром: острые рёбра,
/// гладкое и выемка сразу.
fn shape(at: Vec3) -> Program {
    let body = Shape3::Union {
        shapes: vec![
            Shape3::Box {
                size: [1.0, 0.6, 0.8],
                round: 0.05,
            },
            Shape3::Sphere { radius: 0.45 }.at([0.55, 0.2, 0.0]),
        ],
        smooth: 0.1,
    };
    let holed = Shape3::Subtract {
        base: Box::new(body),
        cut: vec![Shape3::Cylinder {
            height: 2.0,
            radius: 0.15,
            round: 0.0,
        }],
        smooth: 0.0,
    };
    compile(&holed.at(at.to_array())).expect("форма собирается")
}

fn settings(cells: u32) -> ChunkSettings {
    ChunkSettings {
        cells,
        cell: 0.05,
        refine: 1.5,
        levels: 4,
    }
}

type Tri = [[u32; 3]; 3];

/// Треугольники по точным битам вершин, с поворотом тройки к наименьшей вершине (обход
/// сохраняется).
fn triangles(mesh: &ShapeMesh) -> Vec<Tri> {
    mesh.indices
        .chunks_exact(3)
        .map(|t| {
            let v = [0, 1, 2].map(|k| {
                let p = mesh.positions[t[k] as usize];
                [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
            });
            let first = (0..3).min_by_key(|&k| v[k]).unwrap();
            [v[first], v[(first + 1) % 3], v[(first + 2) % 3]]
        })
        .collect()
}

fn all_chunks(program: &Program, s: &ChunkSettings, lod: u8) -> Vec<ShapeMesh> {
    let (lo, hi) = program.bounds_box.unwrap();
    chunks_in_box(lo, hi, lod, s)
        .into_iter()
        .filter_map(|k| mesh_chunk(program, k, s))
        .collect()
}

#[test]
fn chunks_join_without_cracks() {
    let program = shape(Vec3::new(0.3, -0.2, 0.1));
    let s = settings(8);
    let meshes = all_chunks(&program, &s, 0);
    assert!(
        meshes.len() > 8,
        "форма легла на много кусков: {}",
        meshes.len()
    );
    // Каждое ребро по точным битам вершин — ровно в двух треугольниках, по разу в каждую
    // сторону: сетка замкнута и стыки кусков сошлись до бита.
    let mut edges: HashMap<([u32; 3], [u32; 3]), i32> = HashMap::new();
    let mut count = 0;
    for t in meshes.iter().flat_map(triangles) {
        count += 1;
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if a == b {
                continue;
            }
            *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
        }
    }
    assert!(count > 1000, "треугольников {count}");
    let open: Vec<_> = edges.iter().filter(|(_, v)| **v != 0).collect();
    assert!(open.is_empty(), "незамкнутых рёбер {}", open.len());
    let worst = meshes
        .iter()
        .map(|m| m.max_error(&program))
        .fold(0.0, f32::max);
    assert!(
        worst < 0.5 * s.cell,
        "сетка дальше от формы, чем полклетки: {worst}"
    );
}

#[test]
fn small_chunks_equal_one_big_chunk() {
    // Один большой кусок (64 клетки) и те же места мелкими кусками (по 8) дают одни и те
    // же треугольники: резка на куски ничего не меняет.
    let program = shape(Vec3::splat(1.6));
    let big = mesh_chunk(&program, ChunkKey::new(IVec3::ZERO, 0), &settings(64)).unwrap();
    let small: BTreeSet<Tri> = all_chunks(&program, &settings(8), 0)
        .iter()
        .flat_map(triangles)
        .collect();
    let big: BTreeSet<Tri> = triangles(&big).into_iter().collect();
    assert_eq!(big.len(), small.len());
    assert!(big == small, "кусками вышли другие треугольники");
}

#[test]
fn empty_chunks_are_skipped() {
    let program = shape(Vec3::ZERO);
    let s = settings(8);
    // Далеко снаружи и глубоко внутри — ничего.
    assert!(mesh_chunk(&program, ChunkKey::new(IVec3::new(20, 0, 0), 0), &s).is_none());
    let inside = shape(Vec3::ZERO);
    let deep = Shape3::Sphere { radius: 5.0 };
    let deep = compile(&deep).unwrap();
    assert!(mesh_chunk(&deep, ChunkKey::new(IVec3::ZERO, 0), &s).is_none());
    // Кусок на поверхности — есть.
    let (lo, hi) = inside.bounds_box.unwrap();
    assert!(
        chunks_in_box(lo, hi, 0, &s)
            .into_iter()
            .any(|k| mesh_chunk(&inside, k, &s).is_some())
    );
}

#[test]
fn coarse_levels_keep_the_shape() {
    let program = shape(Vec3::new(0.3, -0.2, 0.1));
    let s = settings(8);
    let fine: usize = all_chunks(&program, &s, 0)
        .iter()
        .map(|m| m.triangle_count())
        .sum();
    let coarse = all_chunks(&program, &s, 1);
    let coarse_tris: usize = coarse.iter().map(|m| m.triangle_count()).sum();
    assert!(
        coarse_tris * 3 < fine,
        "уровень крупнее — вчетверо меньше треугольников: {coarse_tris} против {fine}"
    );
    let worst = coarse
        .iter()
        .map(|m| m.max_error(&program))
        .fold(0.0, f32::max);
    assert!(
        worst < 0.5 * s.cell_at(1),
        "крупный уровень ушёл от формы: {worst}"
    );
}

#[test]
fn view_chunks_tile_the_box() {
    let s = ChunkSettings {
        cells: 16,
        cell: 0.25,
        refine: 1.0,
        levels: 4,
    };
    let (lo, hi) = (Vec3::new(-40.0, -5.0, -40.0), Vec3::new(40.0, 10.0, 40.0));
    let eye = Vec3::new(-30.0, 2.0, -30.0);
    let keys = chunks_for_view(lo, hi, eye, &s);
    let near = keys
        .iter()
        .find(|k| {
            let (a, b) = k.bounds(&s);
            eye.cmpge(a).all() && eye.cmplt(b).all()
        })
        .expect("глаз внутри какого-то куска");
    assert_eq!(near.lod, 0, "у глаза самый мелкий уровень");
    assert!(keys.iter().any(|k| k.lod == 3), "вдали самый крупный");
    // Каждая точка коробки — ровно в одном куске.
    let mut seed = 7u32;
    let mut rnd = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    for _ in 0..2000 {
        let p = lo + (hi - lo) * Vec3::new(rnd(), rnd(), rnd());
        let inside = keys
            .iter()
            .filter(|k| {
                let (a, b) = k.bounds(&s);
                p.cmpge(a).all() && p.cmplt(b).all()
            })
            .count();
        assert_eq!(inside, 1, "точка {p} в {inside} кусках");
    }
    let key = ChunkKey::new(IVec3::new(-3, 1, 2), 2);
    for kid in key.children().unwrap() {
        assert_eq!(kid.parent(), key);
    }
}

#[test]
fn chunks_come_from_the_asset_store_once() {
    let assets = reyvec_assets::Assets::new();
    let program = Arc::new(shape(Vec3::ZERO));
    let s = settings(8);
    let (lo, hi) = program.bounds_box.unwrap();
    let jobs: Vec<ChunkJob> = chunks_in_box(lo, hi, 0, &s)
        .into_iter()
        .map(|key| ChunkJob {
            program: program.clone(),
            key,
        })
        .collect();
    let d = ChunkMeshDerive(s);
    let first = assets.derive_many(&d, &jobs);
    let again = assets.derive_many(&d, &jobs);
    assert!(first.iter().any(Option::is_some));
    for (a, b) in first.iter().zip(&again) {
        match (a, b) {
            (Some(a), Some(b)) => assert!(Arc::ptr_eq(a, b), "второй раз — из хранилища"),
            (None, None) => {}
            _ => panic!("второй раз вышло другое"),
        }
    }
    // Другая форма (выкопали яму) — другие ключи.
    let dug = Arc::new(shape(Vec3::new(0.01, 0.0, 0.0)));
    use reyvec_assets::Derive;
    assert_ne!(
        d.key(&jobs[0]),
        d.key(&ChunkJob {
            program: dug,
            key: jobs[0].key
        })
    );
}

/// Замер, не проверка: `cargo test -p reyvec-sdf --release chunk_speed -- --ignored --nocapture`.
#[test]
#[ignore]
fn chunk_speed() {
    let program = shape(Vec3::new(0.3, -0.2, 0.1));
    for cells in [16, 32] {
        let s = ChunkSettings {
            cell: 1.6 / cells as f32 / 4.0,
            ..settings(cells)
        };
        let (lo, hi) = program.bounds_box.unwrap();
        let keys = chunks_in_box(lo, hi, 0, &s);
        let t = std::time::Instant::now();
        let meshes: Vec<_> = keys
            .iter()
            .filter_map(|&k| mesh_chunk(&program, k, &s))
            .collect();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let tris: usize = meshes.iter().map(|m| m.triangle_count()).sum();
        println!(
            "{cells}³: кусков {} (с поверхностью {}), {tris} треугольников, {ms:.1} мс, {:.2} мс на кусок с поверхностью",
            keys.len(),
            meshes.len(),
            ms / meshes.len().max(1) as f64
        );
    }
}
