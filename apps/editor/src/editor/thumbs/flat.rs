//! Миниатюра сцены 2D (А.11): фигуры сцены своими цветами, без света и теней.
//!
//! Сцена читается так же, как в игре (`SceneFile::parse_in` и `build`): фигуры режутся на
//! треугольники, мир сцены один раз считается. Треугольники закрашиваются на процессоре
//! с четырьмя пробами на точку; кадр — по всем фигурам сцены с полями. Свет, тени и слои
//! с масками не считаются: это схема сцены, а не кадр игры.

use std::path::Path;

use reyvec_scene::{SceneFile, ShapeCache};
use reyvec_vector::{Color, Paint, SceneItem, ShapeLibrary};

use super::{Picture, SIZE};

/// Фон миниатюры по фону сцены (линейные цвета): каменная стена «Lab» и светлый пол.
const BACK_LAB: [f32; 3] = [0.055, 0.047, 0.042];
const BACK_PLAIN: [f32; 3] = [0.30, 0.31, 0.33];
/// Поля вокруг фигур — доля кадра.
const MARGIN: f32 = 0.06;
/// Самый большой кадр, в единицах сцены: чуть больше того, что видит игрок на старте
/// (экран по высоте — 2). Длинная сцена показывается куском вокруг героя.
const VIEW: f32 = 3.2;
/// Пробы на точку по стороне (2 × 2).
const SUB: usize = 2;

/// Треугольник в координатах сцены и его цвет (линейный, с прозрачностью).
type Tri = ([[f32; 2]; 3], [f32; 4]);

/// Снять миниатюру файла сцены 2D.
pub(crate) fn scene_2d(path: &Path) -> Result<Picture, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file = SceneFile::parse_in(&text, path.parent()).map_err(|e| e.to_string())?;
    let mut library = ShapeLibrary::new(0.002);
    let mut cache = ShapeCache::new();
    let scene = file
        .build(&mut library, &mut cache)
        .map_err(|e| e.to_string())?;
    let mut tris: Vec<Tri> = Vec::new();
    for item in &scene.items {
        let SceneItem::Shape(inst) = item else {
            continue;
        };
        let (Some(shape), Some(mesh)) = (library.shape(inst.shape), library.mesh(inst.shape))
        else {
            continue;
        };
        let c = paint_color(&shape.paint).multiply(inst.tint);
        if c.a <= 0.01 {
            continue;
        }
        let m = inst.transform.as_coeffs();
        let at = |v: [f32; 2]| {
            let (x, y) = (f64::from(v[0]), f64::from(v[1]));
            [
                (m[0] * x + m[2] * y + m[4]) as f32,
                (m[1] * x + m[3] * y + m[5]) as f32,
            ]
        };
        for t in mesh.indices.chunks_exact(3) {
            let p = [
                at(mesh.vertices[t[0] as usize]),
                at(mesh.vertices[t[1] as usize]),
                at(mesh.vertices[t[2] as usize]),
            ];
            tris.push((p, [c.r, c.g, c.b, c.a]));
        }
    }
    if tris.is_empty() {
        return Err("в сцене нет фигур".into());
    }
    let back = match scene.background {
        reyvec_scene::Background::Lab => BACK_LAB,
        reyvec_scene::Background::Plain => BACK_PLAIN,
    };
    Ok(raster(&tris, scene.player.map(|p| p.at), back))
}

/// Цвет заливки: один цвет или средний цвет градиента.
fn paint_color(p: &Paint) -> Color {
    match p {
        Paint::Solid(c) => *c,
        Paint::Gradient(g) if !g.stops.is_empty() => {
            let n = g.stops.len() as f32;
            let sum = g.stops.iter().fold([0.0f32; 4], |s, st| {
                [
                    s[0] + st.color.r,
                    s[1] + st.color.g,
                    s[2] + st.color.b,
                    s[3] + st.color.a,
                ]
            });
            Color::linear(sum[0] / n, sum[1] / n, sum[2] / n, sum[3] / n)
        }
        Paint::Gradient(_) => Color::linear(0.0, 0.0, 0.0, 0.0),
    }
}

/// Закрасить треугольники по порядку в квадрат `SIZE`. Кадр — по всем фигурам, но не
/// больше [`VIEW`]: тогда вокруг героя `hero` (или середины сцены).
fn raster(tris: &[Tri], hero: Option<[f32; 2]>, back: [f32; 3]) -> Picture {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for (p, _) in tris {
        for v in p {
            lo = [lo[0].min(v[0]), lo[1].min(v[1])];
            hi = [hi[0].max(v[0]), hi[1].max(v[1])];
        }
    }
    let mut span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-3);
    if span > VIEW {
        span = VIEW;
        let mid = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        let c = hero.unwrap_or(mid);
        // Сцена ниже края кадра не уходит: снизу — пол сцены, если он близко.
        let cy = (c[1] + VIEW * 0.25)
            .min(hi[1] - VIEW * 0.5)
            .max(lo[1] + VIEW * 0.5);
        let cx = c[0].clamp(lo[0] + VIEW * 0.5, hi[0] - VIEW * 0.5);
        let (cx, cy) = (
            if hi[0] - lo[0] < VIEW { mid[0] } else { cx },
            if hi[1] - lo[1] < VIEW { mid[1] } else { cy },
        );
        lo = [cx - VIEW * 0.5, cy - VIEW * 0.5];
        hi = [cx + VIEW * 0.5, cy + VIEW * 0.5];
    }
    let n = SIZE as usize;
    let side = (n * SUB) as f32;
    let k = side * (1.0 - 2.0 * MARGIN) / span;
    // По центру; y сцены вверх, у картинки вниз.
    let ox = (side - (hi[0] - lo[0]) * k) * 0.5 - lo[0] * k;
    let oy = (side - (hi[1] - lo[1]) * k) * 0.5 + hi[1] * k;
    let w = n * SUB;
    let mut px = vec![back; w * w];
    for (p, c) in tris {
        let q = p.map(|v| [ox + v[0] * k, oy - v[1] * k]);
        fill(&mut px, w, q, *c);
    }
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let mut s = [0.0f32; 3];
            for dy in 0..SUB {
                for dx in 0..SUB {
                    let v = px[(y * SUB + dy) * w + x * SUB + dx];
                    s = [s[0] + v[0], s[1] + v[1], s[2] + v[2]];
                }
            }
            let d = (SUB * SUB) as f32;
            for ch in s {
                rgba.push(to_srgb8(ch / d));
            }
            rgba.push(255);
        }
    }
    Picture { size: SIZE, rgba }
}

/// Закрасить треугольник `q` (в точках картинки) цветом `c` поверх того, что есть.
fn fill(px: &mut [[f32; 3]], w: usize, q: [[f32; 2]; 3], c: [f32; 4]) {
    let area =
        (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
    if area.abs() < 1e-6 {
        return;
    }
    let x0 = q
        .iter()
        .map(|v| v[0])
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as usize;
    let x1 = (q.iter().map(|v| v[0]).fold(f32::MIN, f32::max).ceil() as usize).min(w);
    let y0 = q
        .iter()
        .map(|v| v[1])
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as usize;
    let y1 = (q.iter().map(|v| v[1]).fold(f32::MIN, f32::max).ceil() as usize).min(w);
    let edge = |a: [f32; 2], b: [f32; 2], x: f32, y: f32| {
        ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])) * area.signum()
    };
    for y in y0..y1 {
        for x in x0..x1 {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            if edge(q[0], q[1], fx, fy) >= 0.0
                && edge(q[1], q[2], fx, fy) >= 0.0
                && edge(q[2], q[0], fx, fy) >= 0.0
            {
                let d = &mut px[y * w + x];
                for i in 0..3 {
                    d[i] = d[i] * (1.0 - c[3]) + c[i] * c[3];
                }
            }
        }
    }
}

fn to_srgb8(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5) as u8
}
