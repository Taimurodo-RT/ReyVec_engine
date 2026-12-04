//! Проверки `reyvec_sdf::field3d` на сценах «3D» из файла (переехали из `reyvec-sdf` в
//! шаге Д.7в: файл сцены 3D теперь здесь).

use glam::{IVec3, Vec3};
use reyvec_sdf::field3d::*;

use reyvec_sdf::Program;
use reyvec_sdf::shape3d::compile;

fn programs(text: &str, time: f32) -> Vec<Program> {
    let scene = crate::SpaceScene::parse(text).unwrap();
    scene
        .frame(time)
        .shapes
        .iter()
        .map(|s| compile(s).unwrap())
        .collect()
}

fn solid(objects: &[Program]) -> Vec<&Program> {
    objects.iter().filter(|o| o.plane().is_none()).collect()
}

fn exact(objects: &[&Program], p: Vec3) -> f32 {
    objects
        .iter()
        .map(|o| o.distance(p).0)
        .fold(f32::INFINITY, f32::min)
}

fn build(objects: &[Program], camera: Vec3, size: i32) -> Field {
    let mut field = Field::new(size);
    field.update(camera, &[], true, &|p, near| {
        solid_distance(objects, p, near)
    });
    field
}

fn rnd(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as f32 / u32::MAX as f32
}

#[test]
fn half_rounding_matches_r16f_precision() {
    for x in [0.3f32, -0.3, 0.123456, 0.5, -0.49999, 1e-3, 2.0] {
        let r = round_half(x);
        assert!((r - x).abs() <= x.abs() * (1.0 / 2048.0), "{x} -> {r}");
        assert_eq!(r.to_bits() & 0x1fff, 0, "{x}: лишние биты");
    }
}

#[test]
fn lower_bound_never_exceeds_truth() {
    let objects = programs(crate::space_file::EXAMPLE, 2.0);
    let solids = solid(&objects);
    let camera = Vec3::new(3.0, 1.2, 2.0);
    let field = build(&objects, camera, 32);
    let mut seed = 777u32;
    let (mut inside, mut tight) = (0, 0);
    for _ in 0..30000 {
        // Точки вокруг камеры на всех слоях: до 2 м — мелкие, дальше — грубые.
        let reach = [0.5, 1.0, 2.0, 4.0][(rnd(&mut seed) * 4.0) as usize % 4];
        let p = camera
            + (Vec3::new(rnd(&mut seed), rnd(&mut seed), rnd(&mut seed)) * 2.0 - 1.0) * reach;
        let Some(lb) = field.lower_bound(p) else {
            continue;
        };
        inside += 1;
        let truth = exact(&solids, p);
        assert!(lb <= truth + 1e-5, "{p}: поле {lb}, правда {truth}");
        let (_, level) = field.sample(p).unwrap();
        // И оценка полезная: не сильно меньше правды (в пределах полосы).
        if lb >= truth.min(band(level)) - 2.0 * level_step(level) {
            tight += 1;
        }
    }
    assert!(inside > 20000, "в поле только {inside} точек");
    assert_eq!(tight, inside, "оценка слишком грубая");
}

#[test]
fn far_from_camera_there_is_no_field() {
    let objects = programs(crate::space_file::EXAMPLE, 2.0);
    let field = build(&objects, Vec3::ZERO, 16);
    // Самый грубый слой: 16 точек по 25 см — 4 м вокруг камеры.
    assert!(field.lower_bound(Vec3::new(0.3, 0.2, 0.1)).is_some());
    assert!(field.lower_bound(Vec3::new(30.0, 0.0, 0.0)).is_none());
}

#[test]
fn moving_objects_update_only_nearby_bricks() {
    let text = crate::space_file::EXAMPLE;
    let camera = Vec3::new(3.0, 1.2, 2.0);
    let before = programs(text, 2.0);
    let after = programs(text, 2.0 + 1.0 / 60.0);
    let changed = changed_bounds(&before, &after).unwrap();
    assert!(!changed.is_empty(), "в примере сцены что-то движется");
    let mut field = build(&before, camera, 32);
    let done = field.update(camera, &changed, false, &|p, near| {
        solid_distance(&after, p, near)
    });
    let all = FIELD_LEVELS * (32 / BRICK).pow(3) as usize;
    assert!(
        done.bricks > 0 && done.bricks < all,
        "пересчитано {} из {all}",
        done.bricks
    );
    // Ровно как собранное заново.
    let fresh = build(&after, camera, 32);
    assert_eq!(field.values, fresh.values);
}

#[test]
fn camera_flight_rebuilds_only_entered_bricks() {
    let objects = programs(crate::space_file::EXAMPLE, 2.0);
    let distance = |p: Vec3, near: f32| solid_distance(&objects, p, near);
    let mut field = build(&objects, Vec3::new(3.0, 1.2, 2.0), 32);
    // На кубик мелкого слоя (25 см) вдоль X: у мелкого слоя входит один слой
    // кубиков, грубые слои могут не сдвинуться вовсе.
    let camera = Vec3::new(3.25, 1.2, 2.0);
    let done = field.update(camera, &[], false, &distance);
    let side = (32 / BRICK).pow(2) as usize;
    assert!(
        done.bricks >= side && done.bricks <= FIELD_LEVELS * side,
        "{done:?}"
    );
    let fresh = build(&objects, camera, 32);
    assert_eq!(field.window.corners, fresh.window.corners);
    for (level, (a, b)) in field.values.iter().zip(&fresh.values).enumerate() {
        // Ячейки кольца у тех же мировых точек — те же числа.
        for z in 0..32 {
            for y in 0..32 {
                for x in 0..32 {
                    let w = field.window.corners[level] + IVec3::new(x, y, z);
                    let s = field.window.slot(w);
                    assert_eq!(a[s], b[s], "слой {level}, точка {w}");
                }
            }
        }
    }
}

#[test]
fn brick_lists_hold_every_object_that_matters() {
    let objects = programs(crate::space_file::EXAMPLE, 2.0);
    let mut window = FieldWindow::new(32);
    let jobs = window.plan(Vec3::new(3.0, 1.2, 2.0), &[], true);
    let mut short = 0;
    for job in &jobs {
        let list = brick_objects(&objects, job);
        let listed: Vec<Program> = list.iter().map(|&i| objects[i as usize].clone()).collect();
        if list.len() < objects.len() {
            short += 1;
        }
        // Углы кубика: по списку — то же число, что по всем предметам.
        let step = level_step(job.level);
        let band = band(job.level);
        for k in [0, 7, 63, 511] {
            let o = IVec3::new(k & 7, (k >> 3) & 7, k >> 6);
            let p = (job.first + o).as_vec3() * step;
            let all = solid_distance(&objects, p, band).clamp(-band, band);
            let some = solid_distance(&listed, p, band).clamp(-band, band);
            assert_eq!(all, some, "{job:?} точка {p}");
        }
    }
    assert!(
        short > jobs.len() / 2,
        "списки почти всегда короче всех предметов"
    );
}

#[test]
fn planes_and_unchanged_objects_are_not_changes() {
    let a = programs(crate::space_file::EXAMPLE, 2.0);
    assert_eq!(changed_bounds(&a, &a), Some(vec![]));
    assert_eq!(changed_bounds(&a, &a[1..]), None);
}

/// Движущееся поле фигуры (опыт 7.18б) пересчитывает поле только вокруг себя, как
/// выдавливание; поле без прямоугольника (как у уровня) — всё поле.
#[test]
fn moving_layer_field_of_a_shape_is_a_local_change() {
    use reyvec_sdf::Shape3;
    use reyvec_sdf::layer_field::LayerField;
    use reyvec_sdf::profile2d::Profile;
    use reyvec_sdf::shape3d::FieldRef;
    let profile = Profile::new("M -0.5 -0.5 L 0.5 -0.5 L 0 0.5 Z").unwrap();
    let layer = LayerField::from_profile(&profile, 1.0);
    let at = |field: &FieldRef, x: f32| {
        compile(
            &Shape3::Field {
                field: field.clone(),
                depth: 0.2,
                round: 0.0,
            }
            .placed([x, 1.0, 0.0], [0.0; 3])
            .paint(1),
        )
        .unwrap()
    };
    let bounded = FieldRef(std::sync::Arc::new(layer));
    let changed = changed_bounds(&[at(&bounded, 0.0)], &[at(&bounded, 0.1)]).unwrap();
    assert_eq!(changed.len(), 2, "старое и новое место");
    assert!(changed.iter().all(|(_, r)| *r < 1.0), "{changed:?}");
    let unbounded = FieldRef(std::sync::Arc::new(
        LayerField::from_profile(&profile, 1.0).without_rect(),
    ));
    assert_eq!(
        changed_bounds(&[at(&unbounded, 0.0)], &[at(&unbounded, 0.1)]),
        None
    );
}
