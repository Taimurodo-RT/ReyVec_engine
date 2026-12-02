//! Гладкий шум для земли 2D и карты высот 3D: значения в узлах сетки по хэшу, между
//! ними — плавная смесь.

pub(crate) fn hash(seed: u32, x: i32, y: i32) -> f32 {
    let mut h = seed
        .wrapping_mul(0x9e37_79b9)
        .wrapping_add((x as u32).wrapping_mul(0x85eb_ca6b))
        .wrapping_add((y as u32).wrapping_mul(0xc2b2_ae35));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

pub(crate) fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Гладкий шум от 0 до 1 по прямой.
pub(crate) fn value_noise_1d(seed: u32, x: f32) -> f32 {
    let i = x.floor();
    let t = smooth(x - i);
    let (a, b) = (hash(seed, i as i32, 0), hash(seed, i as i32 + 1, 0));
    a + (b - a) * t
}

/// Гладкий шум от 0 до 1 на плоскости.
pub(crate) fn value_noise_2d(seed: u32, x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (tx, ty) = (smooth(x - ix), smooth(y - iy));
    let (ix, iy) = (ix as i32, iy as i32);
    let a = hash(seed, ix, iy);
    let b = hash(seed, ix + 1, iy);
    let c = hash(seed, ix, iy + 1);
    let d = hash(seed, ix + 1, iy + 1);
    let top = a + (b - a) * tx;
    let bottom = c + (d - c) * tx;
    top + (bottom - top) * ty
}
