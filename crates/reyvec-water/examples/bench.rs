//! Стенд воды на процессоре (10.5): прорыв плотины каждым способом на сетках разного
//! размера. Печатает среднее время шага (1/60 с) в первые 5 с (вода бежит) и на 60-й
//! секунде (вода улеглась, клетки 2D спят кусками).
//!
//! Запуск: `cargo run --release -p reyvec-water --example bench`.

use reyvec_water::{Cells, Pipes};
use std::time::Instant;

const DT: f32 = 1.0 / 60.0;

/// Средние мс шага: за первые 5 с и за 60-ю секунду.
fn time(mut step: impl FnMut()) -> (f64, f64) {
    let t = Instant::now();
    for _ in 0..300 {
        step();
    }
    let early = t.elapsed().as_secs_f64() * 1000.0 / 300.0;
    for _ in 300..3540 {
        step();
    }
    let t = Instant::now();
    for _ in 0..60 {
        step();
    }
    (early, t.elapsed().as_secs_f64() * 1000.0 / 60.0)
}

fn main() {
    println!("способ            сетка         клеток   шаг 0–5 с   шаг на 60 с   не спят на 60 с");
    for (w, h) in [(256, 128), (512, 256), (1024, 512)] {
        // Ящик со стенами, слева столб воды на треть ширины и половину высоты.
        let mut c = Cells::new([0.0, 0.0], 0.05, w, h);
        for i in 0..w {
            c.set_solid(i, 0, true);
        }
        for j in 0..h {
            c.set_solid(0, j, true);
            c.set_solid(w - 1, j, true);
        }
        for j in 1..h / 2 {
            for i in 1..w / 3 {
                c.set_water(i, j, 1.0);
            }
        }
        let (a, b) = time(|| c.step(DT));
        println!(
            "клетки 2D         {w:>4} × {h:<4}  {:>8}   {a:>7.3} мс   {b:>9.3} мс   {:>8}",
            w * h,
            c.stats().awake
        );
    }
    for n in [128, 256, 512] {
        let mut p = Pipes::new((0.0, 0.0), 0.5, (n, n));
        p.fill((0.0, 0.0), (n as f32 * 0.5 / 3.0, n as f32 * 0.5), 2.0);
        let (a, b) = time(|| p.step(DT));
        println!(
            "высотное поле 3D  {n:>4} × {n:<4}  {:>8}   {a:>7.3} мс   {b:>9.3} мс   {:>8}   подшагов {}",
            n * n,
            p.stats().awake,
            p.stats().substeps
        );
    }
}
