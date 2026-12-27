//! Пирамида глубины (Hi-Z) для отсева кусочков моделей, закрытых другими (Кл.2).
//!
//! Глубина полигонов обратная: 1 — у глаза, 0 — бесконечно далеко (пустой пиксель),
//! проверка глубины «больше». Уровень 0 пирамиды — квадраты 2×2 пикселя, каждый
//! следующий — 2×2 квадрата прошлого (размеры с округлением вверх, поэтому квадрат у
//! края просто меньше). В квадрате хранится самая ДАЛЬНЯЯ глубина его пикселей по всем
//! образцам MSAA, то есть наименьшее число.
//!
//! Кусок закрыт, если его самая ближняя точка дальше самой дальней глубины во всех
//! квадратах, которые он может задеть. Тогда ни один его образец не прошёл бы проверку
//! глубины, и картинка без него та же до пикселя: это «честный» отсев, без угадывания.
//!
//! Слова буфера (как в `hiz_build.slang` и `model_cull.slang`):
//! - 0: 1, если пирамида построена; 1: уровней; 2, 3: ширина и высота кадра в пикселях;
//! - 4…19: матрица «мир → экран», с которой рисовалась глубина (столбцы подряд);
//! - 20 + 2k: первое слово уровня k; 21 + 2k: ширина | высота << 16;
//! - с [`HEADER_WORDS`]: уровни, строка за строкой, числа `f32`.
//!
//! Процессор — эталон: [`build`] и [`occluded`] считают то же, что шейдеры, и
//! проверяются тестами против перебора.

#[cfg(test)]
use glam::{Mat4, Vec3, Vec4};

/// Слов заголовка пирамиды.
pub(crate) const HEADER_WORDS: usize = 64;
/// Больше уровней не бывает: 2^17 пикселей по стороне.
pub(crate) const MAX_LEVELS: usize = 16;

/// Уровни пирамиды для кадра `w × h`: (первое слово, ширина, высота).
pub(crate) fn levels(w: u32, h: u32) -> Vec<(u32, u32, u32)> {
    let mut out = Vec::new();
    let (mut lw, mut lh) = (w.div_ceil(2).max(1), h.div_ceil(2).max(1));
    let mut at = HEADER_WORDS as u32;
    loop {
        out.push((at, lw, lh));
        at += lw * lh;
        if (lw == 1 && lh == 1) || out.len() == MAX_LEVELS {
            return out;
        }
        lw = lw.div_ceil(2);
        lh = lh.div_ceil(2);
    }
}

/// Слов буфера пирамиды для кадра `w × h`.
pub(crate) fn words(w: u32, h: u32) -> usize {
    levels(w, h)
        .last()
        .map_or(HEADER_WORDS, |&(at, lw, lh)| (at + lw * lh) as usize)
}

/// Строит пирамиду по глубине кадра `w × h`: `depth[(y * w + x) * samples + s]` —
/// как `hiz_build.slang` (уровень 0 — из картинки глубины, дальше — уровень из уровня).
#[cfg(test)]
pub(crate) fn build(depth: &[f32], w: u32, h: u32, samples: u32, view_proj: Mat4) -> Vec<u32> {
    let levels = levels(w, h);
    let mut out = vec![0u32; words(w, h)];
    out[0] = 1;
    out[1] = levels.len() as u32;
    out[2] = w;
    out[3] = h;
    for (k, v) in view_proj.to_cols_array().iter().enumerate() {
        out[4 + k] = v.to_bits();
    }
    for (k, &(at, lw, lh)) in levels.iter().enumerate() {
        out[20 + 2 * k] = at;
        out[21 + 2 * k] = lw | lh << 16;
    }
    for (k, &(at, lw, lh)) in levels.iter().enumerate() {
        for y in 0..lh {
            for x in 0..lw {
                let mut far = f32::INFINITY;
                if k == 0 {
                    for py in 2 * y..(2 * y + 2).min(h) {
                        for px in 2 * x..(2 * x + 2).min(w) {
                            for s in 0..samples {
                                far = far.min(depth[((py * w + px) * samples + s) as usize]);
                            }
                        }
                    }
                } else {
                    let (pat, pw, ph) = levels[k - 1];
                    for py in 2 * y..(2 * y + 2).min(ph) {
                        for px in 2 * x..(2 * x + 2).min(pw) {
                            far = far.min(f32::from_bits(out[(pat + py * pw + px) as usize]));
                        }
                    }
                }
                out[(at + y * lw + x) as usize] = far.to_bits();
            }
        }
    }
    out
}

/// Закрыт ли шар (`center`, `r`) глубиной пирамиды `hiz` — как `occluded` в
/// `model_cull.slang`. «Да» — только если наверняка: шар целиком перед глазом, на экране,
/// и его ближняя точка дальше самой дальней глубины во всех квадратах под ним.
#[cfg(test)]
pub(crate) fn occluded(hiz: &[u32], center: Vec3, r: f32) -> bool {
    let word = |k: usize| hiz.get(k).copied().unwrap_or(0);
    if word(0) != 1 {
        return false;
    }
    let count = (word(1) as usize).min(MAX_LEVELS);
    let (w, h) = (word(2), word(3));
    if count == 0 || w == 0 || h == 0 {
        return false;
    }
    let mut m = [0f32; 16];
    for (k, v) in m.iter_mut().enumerate() {
        *v = f32::from_bits(word(4 + k));
    }
    let vp = Mat4::from_cols_array(&m);
    // Углы куба вокруг шара: ближняя точка шара не ближе ближнего угла.
    let (mut lo, mut hi, mut near) = (Vec3::splat(f32::INFINITY), Vec3::NEG_INFINITY, 0f32);
    for k in 0..8 {
        let s = Vec3::new(
            if k & 1 == 0 { -r } else { r },
            if k & 2 == 0 { -r } else { r },
            if k & 4 == 0 { -r } else { r },
        );
        let c = vp * Vec4::from((center + s, 1.0));
        if c.w <= 1e-6 {
            return false;
        }
        let n = c.truncate() / c.w;
        if n.z >= 1.0 {
            return false;
        }
        lo = lo.min(n);
        hi = hi.max(n);
        near = near.max(n.z);
    }
    if hi.x < -1.0 || hi.y < -1.0 || lo.x > 1.0 || lo.y > 1.0 {
        return false;
    }
    // Пиксели под шаром, с запасом в пиксель (образцы MSAA внутри пикселя).
    let pixel = |v: f32, size: u32| ((v * 0.5 + 0.5) * size as f32).floor();
    let clamp = |v: f32, size: u32| v.clamp(0.0, (size - 1) as f32) as u32;
    let (x0, x1) = (
        clamp(pixel(lo.x, w) - 1.0, w),
        clamp(pixel(hi.x, w) + 1.0, w),
    );
    let (y0, y1) = (
        clamp(pixel(lo.y, h) - 1.0, h),
        clamp(pixel(hi.y, h) + 1.0, h),
    );
    // Уровень, на котором под шаром не больше 2×2 квадратов.
    let mut k = 0;
    while k + 1 < count
        && ((x1 >> (k + 1)) - (x0 >> (k + 1)) > 1 || (y1 >> (k + 1)) - (y0 >> (k + 1)) > 1)
    {
        k += 1;
    }
    let at = word(20 + 2 * k);
    let dims = word(21 + 2 * k);
    let (lw, lh) = (dims & 0xffff, dims >> 16);
    let mut far = f32::INFINITY;
    for ty in (y0 >> (k + 1))..=(y1 >> (k + 1)).min(lh.saturating_sub(1)) {
        for tx in (x0 >> (k + 1))..=(x1 >> (k + 1)).min(lw.saturating_sub(1)) {
            far = far.min(f32::from_bits(word((at + ty * lw + tx) as usize)));
        }
    }
    near < far
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Простые псевдослучайные числа от 0 до 1 (тестам не нужна библиотека).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }
    }

    fn camera(w: u32, h: u32) -> Mat4 {
        let proj = Mat4::perspective_infinite_reverse_rh(1.0, w as f32 / h as f32, 0.1);
        let view = Mat4::look_at_rh(Vec3::new(0.0, 1.0, 6.0), Vec3::ZERO, Vec3::Y);
        proj * view
    }

    /// Глубина кадра, где дальняя половина пустая, а ближняя — стена на расстоянии 3 м
    /// с дырой и ступеньками.
    fn depth(w: u32, h: u32, samples: u32, rng: &mut Rng) -> Vec<f32> {
        let mut d = vec![0f32; (w * h * samples) as usize];
        for y in 0..h {
            for x in 0..w {
                for s in 0..samples {
                    let hole = (x > w / 3 && x < w / 2 && y > h / 4 && y < h / 2) || x < w / 8;
                    let v = if hole {
                        0.0
                    } else {
                        0.1 / (3.0 + (x / 7) as f32 * 0.05) * (1.0 + 0.02 * rng.next())
                    };
                    d[((y * w + x) * samples + s) as usize] = v;
                }
            }
        }
        d
    }

    #[test]
    fn levels_cover_every_pixel_and_end_in_one_square() {
        for (w, h) in [(1, 1), (7, 3), (1920, 1080), (33, 1)] {
            let l = levels(w, h);
            assert_eq!(l[0].1, w.div_ceil(2));
            let &(_, lw, lh) = l.last().unwrap();
            assert_eq!((lw, lh), (1, 1), "{w}×{h}");
            for (k, &(_, lw, lh)) in l.iter().enumerate() {
                let s = 2u32 << k;
                assert!(lw * s >= w && lh * s >= h);
            }
        }
    }

    #[test]
    fn pyramid_squares_hold_the_farthest_depth_below_them() {
        let mut rng = Rng(7);
        let (w, h, samples) = (37, 23, 4);
        let d = depth(w, h, samples, &mut rng);
        let hiz = build(&d, w, h, samples, camera(w, h));
        for (k, &(at, lw, lh)) in levels(w, h).iter().enumerate() {
            let s = 2u32 << k;
            for y in 0..lh {
                for x in 0..lw {
                    let mut far = f32::INFINITY;
                    for py in y * s..((y + 1) * s).min(h) {
                        for px in x * s..((x + 1) * s).min(w) {
                            for q in 0..samples {
                                far = far.min(d[((py * w + px) * samples + q) as usize]);
                            }
                        }
                    }
                    assert_eq!(f32::from_bits(hiz[(at + y * lw + x) as usize]), far);
                }
            }
        }
    }

    /// Перебор: у закрытого шара ни одна его точка на экране не ближе глубины своего
    /// пикселя. И отсев работает: шары за стеной закрыты.
    #[test]
    fn occluded_spheres_never_beat_the_depth_test() {
        let mut rng = Rng(11);
        let (w, h, samples) = (96, 64, 4);
        let vp = camera(w, h);
        let d = depth(w, h, samples, &mut rng);
        let hiz = build(&d, w, h, samples, vp);
        let mut closed = 0;
        for _ in 0..3000 {
            let center = Vec3::new(
                (rng.next() - 0.5) * 8.0,
                (rng.next() - 0.5) * 6.0 + 1.0,
                -rng.next() * 30.0 + 4.0,
            );
            let r = 0.05 + rng.next() * 1.5;
            if !occluded(&hiz, center, r) {
                continue;
            }
            closed += 1;
            for _ in 0..400 {
                let dir = Vec3::new(rng.next() - 0.5, rng.next() - 0.5, rng.next() - 0.5);
                let p = center + dir.normalize_or_zero() * r * rng.next().sqrt();
                let c = vp * Vec4::from((p, 1.0));
                assert!(c.w > 0.0);
                let n = c.truncate() / c.w;
                let px = ((n.x * 0.5 + 0.5) * w as f32).floor();
                let py = ((n.y * 0.5 + 0.5) * h as f32).floor();
                if px < 0.0 || py < 0.0 || px >= w as f32 || py >= h as f32 {
                    continue;
                }
                let at = (py as u32 * w + px as u32) * samples;
                for q in 0..samples {
                    assert!(
                        n.z <= d[(at + q) as usize],
                        "точка {p} шара {center} r {r} прошла бы проверку глубины"
                    );
                }
            }
        }
        assert!(closed > 300, "закрыто только {closed} шаров");
    }

    #[test]
    fn empty_or_unbuilt_pyramid_closes_nothing() {
        let (w, h) = (16, 16);
        let vp = camera(w, h);
        let empty = build(&vec![0.0; (w * h) as usize], w, h, 1, vp);
        assert!(!occluded(&empty, Vec3::new(0.0, 0.0, -20.0), 0.5));
        assert!(!occluded(&[], Vec3::ZERO, 1.0));
        let wall = build(&vec![1.0; (w * h) as usize], w, h, 1, vp);
        assert!(occluded(&wall, Vec3::new(0.0, 0.0, -20.0), 0.5));
        // Шар за глазом не отбрасывается этой проверкой.
        assert!(!occluded(&wall, Vec3::new(0.0, 1.0, 9.0), 0.5));
    }
}
