//! Гр.4: сколько раз шаг мира просит память у системы (идея из языка Blood: «ни одного
//! выделения за кадр»). Счётчик — свой распределитель памяти только этой проверки.
//!
//! Цель — ноль, но сегодня шаг выделяет память, поэтому тест держит потолок по замеру
//! (`BUDGET`): больше — значит, правка добавила выделения в каждый шаг, и это видно сразу.
//! Снизили — потолок опускается в том же PR. Числа печатаются (`--nocapture`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

struct Counting;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: только считает и передаёт вызов системному распределителю как есть.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        }
        // SAFETY: условие вызова то же, что у GlobalAlloc::alloc.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: память выделена System с тем же layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            BYTES.fetch_add(size as u64, Ordering::Relaxed);
        }
        // SAFETY: условие вызова то же, что у GlobalAlloc::realloc.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Сцены и потолок выделений на шаг (среднее за `MEASURED` шагов после разгона).
/// Замер 2026-12-27 (Linux): 799, 599, 1029, 1414; после чистки выделений в шаге
/// (9.22, PR 917) — 655, 591, 1003, 876. Потолок с запасом в четверть на разницу систем. Откуда они (`docs/roadmap/gotovye-resheniya.md`, Гр.4): поверхности
/// физики собираются заново каждый шаг (`Surface::of_collider`, `soft_surfaces`), части
/// сцены копируются (`ScenePart::to_vec`), запросы ECS создаются каждый шаг
/// (`QueryState::new`), скрипты.
const BUDGET: &[(&str, f64)] = &[
    ("first-room.rscene", 820.0),
    ("logic-room.rscene", 740.0),
    ("physics-polygon.rscene", 1260.0),
    ("scripts-stress.rscene", 1100.0),
];
const WARM: u64 = 120;
const MEASURED: u64 = 120;

#[test]
fn world_step_allocations_stay_under_budget() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes");
    let mut over = Vec::new();
    for &(name, budget) in BUDGET {
        let text = std::fs::read_to_string(dir.join(name)).expect("файл сцены");
        let file = reyvec_scene::SceneFile::parse_in(&text, Some(&dir)).expect("сцена");
        let mut library = reyvec_vector::ShapeLibrary::new(0.001);
        let mut world = reyvec_scene::SceneWorld::new(
            &file,
            &mut library,
            &mut reyvec_scene::ShapeCache::new(),
        )
        .expect("мир");
        let step = |world: &mut reyvec_scene::SceneWorld, n: u64| {
            let (input, pointer) = reyvec_scene::repeat::repeat_input(n);
            world.set_input(input);
            world.set_pointer(pointer);
            world.update_at(n as f64 / 60.0);
        };
        for n in 1..=WARM {
            step(&mut world, n);
        }
        ALLOCS.store(0, Ordering::Relaxed);
        BYTES.store(0, Ordering::Relaxed);
        COUNTING.store(true, Ordering::Relaxed);
        for n in WARM + 1..=WARM + MEASURED {
            step(&mut world, n);
        }
        COUNTING.store(false, Ordering::Relaxed);
        let per = ALLOCS.load(Ordering::Relaxed) as f64 / MEASURED as f64;
        let bytes = BYTES.load(Ordering::Relaxed) as f64 / MEASURED as f64;
        eprintln!("{name}: выделений на шаг {per:.1}, байт на шаг {bytes:.0} (потолок {budget})");
        if per > budget {
            over.push(format!("{name}: {per:.1} > {budget}"));
        }
    }
    assert!(over.is_empty(), "выделений в шаге больше потолка: {over:?}");
}
