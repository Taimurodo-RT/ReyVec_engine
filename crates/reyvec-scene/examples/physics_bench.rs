//! Замер шага физики без окна: сцены-нагрузки 2D и 3D, время шага и отпечаток итога.
//!
//! Запуск: `cargo run --release -p reyvec-scene --example physics_bench`.
//! Печатает для каждой сцены среднее время шага физики и всего шага логики (2D) за
//! «шумную» часть (тела двигаются) и за спокойную (тела спят), а в конце — отпечаток
//! итога: одинаковый отпечаток у двух сборок значит, что они считают мир до бита одинаково.

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use reyvec_scene::repeat::{fnv1a, repeat_input, world_fingerprint};
use reyvec_scene::space_physics::SpacePhysics;
use reyvec_scene::{SceneFile, SceneWorld, ShapeCache};
use reyvec_space::SpaceScene;
use reyvec_vector::ShapeLibrary;

/// Считает выделения памяти (все потоки): сколько раз за шаг мир просит память.
struct Counting;

static ALLOCS: AtomicU64 = AtomicU64::new(0);

// SAFETY: только передаёт вызовы системному распределителю и считает их.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: тот же договор, что у вызывающего.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: тот же договор, что у вызывающего.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: тот же договор, что у вызывающего.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const SCENES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes");

fn bench_2d(name: &str, seconds: u64) {
    let dir = Path::new(SCENES);
    let text = std::fs::read_to_string(dir.join(name)).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut world =
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
    let mut per_second = Vec::new();
    for second in 0..seconds {
        let (mut phys, mut logic) = (0.0, 0.0);
        let mut step_allocs = 0u64;
        for k in 1..=60 {
            let step = second * 60 + k;
            let (input, pointer) = repeat_input(step);
            world.set_input(input);
            world.set_pointer(pointer);
            let before = ALLOCS.load(Ordering::Relaxed);
            let started = Instant::now();
            world.update_at(step as f64 / 60.0);
            logic += started.elapsed().as_secs_f64() * 1000.0;
            step_allocs += ALLOCS.load(Ordering::Relaxed) - before;
            phys += world.snapshot().physics.map_or(0.0, |p| p.step_ms);
        }
        let s = world.snapshot().physics.unwrap_or_default();
        per_second.push((
            phys / 60.0,
            logic / 60.0,
            s.bodies,
            s.sleeping,
            step_allocs / 60,
        ));
    }
    let print = |label: &str, from: usize, to: usize| {
        let part = &per_second[from..to];
        let n = part.len() as f64;
        let phys: f64 = part.iter().map(|p| p.0).sum::<f64>() / n;
        let logic: f64 = part.iter().map(|p| p.1).sum::<f64>() / n;
        let sleeping = part.last().map_or(0, |p| p.3);
        let allocs = part.iter().map(|p| p.4).sum::<u64>() / part.len() as u64;
        println!(
            "  {label}: физика {phys:.3} мс, логика {logic:.3} мс, выделений памяти за шаг {allocs} (спят в конце {sleeping})"
        );
    };
    println!("2D {name}: тел {}", per_second[0].2);
    print("секунды 0–3 ", 0, 3);
    print("секунды 3–10", 3, per_second.len());
    println!("  отпечаток {:016x}", world_fingerprint(&mut world));
}

fn bench_3d(path: &Path, seconds: u32) {
    let dir = path.parent().unwrap().to_path_buf();
    let name = path.file_name().unwrap().to_string_lossy();
    let text = std::fs::read_to_string(path).unwrap();
    let scene = SpaceScene::parse_in(&text, Some(&dir)).unwrap();
    let mut p = SpacePhysics::new(&scene).unwrap().unwrap();
    let mut total = 0.0;
    let mut steps = 0u32;
    let mut allocs = 0u64;
    for _ in 0..seconds * 60 {
        let before = ALLOCS.load(Ordering::Relaxed);
        let started = Instant::now();
        steps += p.advance(1.0 / 60.0);
        total += started.elapsed().as_secs_f64() * 1000.0;
        allocs += ALLOCS.load(Ordering::Relaxed) - before;
    }
    let st = p.stats();
    let mut bytes = Vec::new();
    for q in p.places() {
        for v in q.at.iter().chain(q.turn.iter()) {
            bytes.extend_from_slice(&v.to_bits().to_le_bytes());
        }
    }
    println!(
        "3D {name}: тел {}, не спят {}, шагов {steps}, кадр мира {:.3} мс, выделений памяти за шаг {}",
        st.bodies,
        st.awake,
        total / f64::from(seconds * 60),
        allocs / u64::from(steps.max(1))
    );
    println!("  отпечаток {:016x}", fnv1a(&bytes));
}

fn main() {
    let only = std::env::args().nth(1);
    let want = |s: &str| only.as_deref().is_none_or(|o| s.contains(o));
    for name in [
        "physics-stress.rscene",
        "physics-polygon.rscene",
        "scripts-stress.rscene",
        "first-room.rscene",
    ] {
        if want(name) {
            bench_2d(name, 10);
        }
    }
    for name in ["physics-stress.rspace", "warehouse-physics.rspace"] {
        if want(name) {
            bench_3d(&Path::new(SCENES).join("3d").join(name), 10);
        }
    }
    // Своя сцена 3D (например, та же яма с большим числом тел): путь в переменной.
    if let Ok(extra) = std::env::var("REYVEC_BENCH_3D") {
        bench_3d(Path::new(&extra), 10);
    }
}
