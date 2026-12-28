//! Растяжение FSR 1 (AMD FidelityFX Super Resolution 1, EASU) для сцены «3D» в
//! уменьшенном разрешении — по одному кадру, без накопления по времени.
//!
//! Перевод функций `FsrEasuF`, `FsrEasuSetF` и `FsrEasuTapF` из `ffx_fsr1.h`
//! (github.com/GPUOpen-Effects/FidelityFX-FSR, v1.20210629, лицензия MIT,
//! © 2021 Advanced Micro Devices, Inc.) без gather4: двенадцать точек читаются по одной.
//! Приближённые обратные числа — те же битовые приёмы, что в `ffx_a.h`
//! (`APrxLoRcpF1`, `APrxLoRsqF1`), поэтому процессор и шейдер считают одинаково.
//!
//! Резкость RCAS (Гр.2) — перевод `FsrRcasF` оттуда же (без `FSR_RCAS_DENOISE`). Она
//! рассчитана на цвета от 0 до 1, а у нас цвет до сведения к экрану бывает ярче белого,
//! поэтому RCAS работает над `c / (1 + c)` и возвращает обратно (`to_unit`, `from_unit`).
//! Чтобы не заводить ещё одну картинку и проход, растянутые соседи (крест вокруг
//! пикселя) считаются тем же EASU в том же шейдере.
//!
//! Процессор — эталон: [`easu`] и [`rcas`] считают то же, что `fsr_easu` и `fsr_rcas`
//! в `shaders/include/fsr1.slang`, и проверяются тестами.

/// `APrxLoRcpF1`: грубое 1/x.
pub(crate) fn rcp_lo(x: f32) -> f32 {
    f32::from_bits(0x7ef0_7ebbu32.wrapping_sub(x.to_bits()))
}

/// `APrxLoRsqF1`: грубое 1/√x.
pub(crate) fn rsq_lo(x: f32) -> f32 {
    f32::from_bits(0x5f34_7d74u32.wrapping_sub(x.to_bits() >> 1))
}

/// `APrxMedRcpF1`: 1/x поточнее (один шаг Ньютона).
pub(crate) fn rcp_med(x: f32) -> f32 {
    let b = f32::from_bits(0x7ef1_9fffu32.wrapping_sub(x.to_bits()));
    b * (-b * x + 2.0)
}

/// Предел резкости RCAS (`FSR_RCAS_LIMIT`).
const RCAS_LIMIT: f32 = 0.25 - 1.0 / 16.0;

/// Сила резкости RCAS из «ступеней ослабления» (`FsrRcasCon`: 0 — наибольшая).
pub(crate) fn rcas_strength(stops: f32) -> f32 {
    (-stops).exp2()
}

/// Цвет до белого и обратно: RCAS считает в нём.
pub(crate) fn to_unit(c: f32) -> f32 {
    let c = c.max(0.0);
    c / (1.0 + c)
}

pub(crate) fn from_unit(t: f32) -> f32 {
    let t = t.clamp(0.0, 0.999);
    t / (1.0 - t)
}

/// `FsrRcasF`: пиксель `e` с соседями креста `b` (сверху), `d` (слева), `f` (справа),
/// `h` (снизу), цвета от 0 до 1; `strength` — [`rcas_strength`].
pub(crate) fn rcas(
    b: [f32; 3],
    d: [f32; 3],
    e: [f32; 3],
    f: [f32; 3],
    h: [f32; 3],
    strength: f32,
) -> [f32; 3] {
    let mut lobe = f32::NEG_INFINITY;
    for ch in 0..3 {
        let mn4 = b[ch].min(d[ch]).min(f[ch]).min(h[ch]);
        let mx4 = b[ch].max(d[ch]).max(f[ch]).max(h[ch]);
        let hit_min = mn4.min(e[ch]) * (1.0 / (4.0 * mx4));
        let hit_max = (1.0 - mx4.max(e[ch])) * (1.0 / (4.0 * mn4 - 4.0));
        lobe = lobe.max((-hit_min).max(hit_max));
    }
    let lobe = (-RCAS_LIMIT).max(lobe.min(0.0)) * strength;
    let r = rcp_med(4.0 * lobe + 1.0);
    [0, 1, 2].map(|ch| (lobe * b[ch] + lobe * d[ch] + lobe * h[ch] + lobe * f[ch] + e[ch]) * r)
}

fn sat(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

/// Яркость «умноженная на 2» из FSR: b/2 + r/2 + g.
fn luma(c: [f32; 3]) -> f32 {
    c[2] * 0.5 + (c[0] * 0.5 + c[1])
}

/// `FsrEasuSetF`: направление и длина перепада вокруг точки `c` (крест a, b, c, d, e).
fn set(dir: &mut [f32; 2], len: &mut f32, w: f32, l: [f32; 5]) {
    let [a, b, c, d, e] = l;
    let dc = d - c;
    let cb = c - b;
    let mut len_x = rcp_lo(dc.abs().max(cb.abs()));
    let dir_x = d - b;
    dir[0] += dir_x * w;
    len_x = sat(dir_x.abs() * len_x);
    len_x *= len_x;
    *len += len_x * w;
    let ec = e - c;
    let ca = c - a;
    let mut len_y = rcp_lo(ec.abs().max(ca.abs()));
    let dir_y = e - a;
    dir[1] += dir_y * w;
    len_y = sat(dir_y.abs() * len_y);
    len_y *= len_y;
    *len += len_y * w;
}

/// `FsrEasuTapF`: вклад одной точки (приближение ланцоша 2 по повёрнутому смещению).
#[allow(clippy::too_many_arguments)]
fn tap(
    sum: &mut [f32; 3],
    weight: &mut f32,
    off: [f32; 2],
    dir: [f32; 2],
    len: [f32; 2],
    lob: f32,
    clp: f32,
    c: [f32; 3],
) {
    let vx = (off[0] * dir[0] + off[1] * dir[1]) * len[0];
    let vy = (off[0] * -dir[1] + off[1] * dir[0]) * len[1];
    let d2 = (vx * vx + vy * vy).min(clp);
    let mut wb = 2.0 / 5.0 * d2 - 1.0;
    let mut wa = lob * d2 - 1.0;
    wb *= wb;
    wa *= wa;
    let wb = 25.0 / 16.0 * wb - (25.0 / 16.0 - 1.0);
    let w = wb * wa;
    for k in 0..3 {
        sum[k] += c[k] * w;
    }
    *weight += w;
}

/// Цвет пикселя `ip` кадра `dw × dh`, растянутого из картинки `sw × sh` (`fetch` —
/// точка картинки, координаты уже зажаты в её пределы) — как `FsrEasuF`.
pub(crate) fn easu_pixel(
    fetch: &dyn Fn(i32, i32) -> [f32; 3],
    ip: [u32; 2],
    (sw, sh): (u32, u32),
    (dw, dh): (u32, u32),
) -> [f32; 3] {
    let scale = [sw as f32 / dw as f32, sh as f32 / dh as f32];
    let pp = [
        ip[0] as f32 * scale[0] + (0.5 * scale[0] - 0.5),
        ip[1] as f32 * scale[1] + (0.5 * scale[1] - 0.5),
    ];
    let fp = [pp[0].floor(), pp[1].floor()];
    let pp = [pp[0] - fp[0], pp[1] - fp[1]];
    let (fx, fy) = (fp[0] as i32, fp[1] as i32);
    let at = |x: i32, y: i32| fetch(fx + x, fy + y);
    //    b c
    //  e f g h
    //  i j k l
    //    n o
    let (b, c) = (at(0, -1), at(1, -1));
    let (e, f, g, h) = (at(-1, 0), at(0, 0), at(1, 0), at(2, 0));
    let (i, j, k, l) = (at(-1, 1), at(0, 1), at(1, 1), at(2, 1));
    let (n, o) = (at(0, 2), at(1, 2));
    let [bl, cl, el, fl, gl, hl, il, jl, kl, ll, nl, ol] =
        [b, c, e, f, g, h, i, j, k, l, n, o].map(luma);
    let mut dir = [0f32; 2];
    let mut len = 0f32;
    let (px, py) = (pp[0], pp[1]);
    set(
        &mut dir,
        &mut len,
        (1.0 - px) * (1.0 - py),
        [bl, el, fl, gl, jl],
    );
    set(&mut dir, &mut len, px * (1.0 - py), [cl, fl, gl, hl, kl]);
    set(&mut dir, &mut len, (1.0 - px) * py, [fl, il, jl, kl, nl]);
    set(&mut dir, &mut len, px * py, [gl, jl, kl, ll, ol]);
    let dir_r = dir[0] * dir[0] + dir[1] * dir[1];
    let zero = dir_r < 1.0 / 32768.0;
    let dir_r = if zero { 1.0 } else { rsq_lo(dir_r) };
    if zero {
        dir[0] = 1.0;
    }
    dir = [dir[0] * dir_r, dir[1] * dir_r];
    let len = len * 0.5;
    let len = len * len;
    let stretch = (dir[0] * dir[0] + dir[1] * dir[1]) * rcp_lo(dir[0].abs().max(dir[1].abs()));
    let len2 = [1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len];
    let lob = 0.5 + ((1.0 / 4.0 - 0.04) - 0.5) * len;
    let clp = rcp_lo(lob);
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for q in [f, g, j, k] {
        for ch in 0..3 {
            lo[ch] = lo[ch].min(q[ch]);
            hi[ch] = hi[ch].max(q[ch]);
        }
    }
    let mut sum = [0f32; 3];
    let mut weight = 0f32;
    for (off, col) in [
        ([0.0, -1.0], b),
        ([1.0, -1.0], c),
        ([-1.0, 1.0], i),
        ([0.0, 1.0], j),
        ([0.0, 0.0], f),
        ([-1.0, 0.0], e),
        ([1.0, 1.0], k),
        ([2.0, 1.0], l),
        ([2.0, 0.0], h),
        ([1.0, 0.0], g),
        ([1.0, 2.0], o),
        ([0.0, 2.0], n),
    ] {
        let off = [off[0] - px, off[1] - py];
        tap(&mut sum, &mut weight, off, dir, len2, lob, clp, col);
    }
    let r = 1.0 / weight;
    [0, 1, 2].map(|ch| (sum[ch] * r).max(lo[ch]).min(hi[ch]))
}

/// Растягивает картинку `src` (`sw × sh`, строка за строкой) в `dw × dh`.
#[cfg(test)]
pub(crate) fn easu(src: &[[f32; 3]], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<[f32; 3]> {
    let fetch = |x: i32, y: i32| {
        let x = x.clamp(0, sw as i32 - 1) as u32;
        let y = y.clamp(0, sh as i32 - 1) as u32;
        src[(y * sw + x) as usize]
    };
    let mut out = Vec::with_capacity((dw * dh) as usize);
    for y in 0..dh {
        for x in 0..dw {
            out.push(easu_pixel(&fetch, [x, y], (sw, sh), (dw, dh)));
        }
    }
    out
}

/// EASU и RCAS вместе (как `fsr_upscale` в шейдере): растянутый пиксель и четыре
/// растянутых соседа (у края кадра — сам пиксель), RCAS в цвете до белого.
pub(crate) fn easu_rcas_pixel(
    fetch: &dyn Fn(i32, i32) -> [f32; 3],
    ip: [u32; 2],
    src: (u32, u32),
    dst: (u32, u32),
    strength: f32,
) -> [f32; 3] {
    let at = |dx: i32, dy: i32| {
        let x = (ip[0] as i32 + dx).clamp(0, dst.0 as i32 - 1) as u32;
        let y = (ip[1] as i32 + dy).clamp(0, dst.1 as i32 - 1) as u32;
        easu_pixel(fetch, [x, y], src, dst).map(to_unit)
    };
    rcas(at(0, -1), at(-1, 0), at(0, 0), at(1, 0), at(0, 1), strength).map(from_unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Сила в шейдере (RCAS_STRENGTH в raymarch_upscale.slang) — 0,2 ступени, как у AMD.
    #[test]
    fn shader_strength_is_two_tenths_of_a_stop() {
        assert!((rcas_strength(0.2) - 0.870_550_6).abs() < 1e-6);
    }

    #[test]
    fn rcas_keeps_flat_and_never_rings_past_the_cross() {
        let flat = [0.4, 0.2, 0.7];
        let out = rcas(flat, flat, flat, flat, flat, 1.0);
        for ch in 0..3 {
            assert!((out[ch] - flat[ch]).abs() < 5e-3, "{out:?}");
        }
        // Светлая точка в тёмном кресте: ярче не становится, а темнее белого — да.
        let (dark, light) = ([0.2; 3], [0.6; 3]);
        let out = rcas(dark, dark, light, dark, dark, 1.0);
        assert!(out[0] > 0.6 - 1e-3 && out[0] <= 1.0, "{out:?}");
        // Сила 0 — без изменений (с точностью приближённого 1/x).
        let out = rcas(dark, dark, light, dark, dark, 0.0);
        assert!((out[0] - 0.6).abs() < 5e-3, "{out:?}");
        // Цвет до белого и обратно — тот же.
        for c in [0.0, 0.3, 1.0, 7.5] {
            assert!((from_unit(to_unit(c)) - c).abs() < 1e-3 * (1.0 + c));
        }
    }

    /// Перепад после EASU с RCAS круче, чем без него. Кайма у резкости есть (так задумано
    /// в FSR), но маленькая: не дальше 0,1 за пределами перепада.
    #[test]
    fn rcas_makes_the_stretched_edge_steeper() {
        let (sw, sh) = (16u32, 8u32);
        let src: Vec<[f32; 3]> = (0..sw * sh)
            .map(|i| [if i % sw >= 8 { 0.8 } else { 0.1 }; 3])
            .collect();
        let fetch = |x: i32, y: i32| {
            src[(y.clamp(0, sh as i32 - 1) as u32 * sw + x.clamp(0, sw as i32 - 1) as u32) as usize]
        };
        let (dw, dh) = (2 * sw, 2 * sh);
        let y = dh / 2;
        let row = |sharp: bool| -> Vec<f32> {
            (0..dw)
                .map(|x| {
                    if sharp {
                        easu_rcas_pixel(&fetch, [x, y], (sw, sh), (dw, dh), rcas_strength(0.2))[0]
                    } else {
                        easu_pixel(&fetch, [x, y], (sw, sh), (dw, dh))[0]
                    }
                })
                .collect()
        };
        let (soft, sharp) = (row(false), row(true));
        let steep = |r: &[f32]| {
            r.windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max)
        };
        assert!(steep(&sharp) >= steep(&soft) - 1e-4, "{soft:?} {sharp:?}");
        assert!(sharp.iter().all(|&v| (0.0..=0.9).contains(&v)), "{sharp:?}");
    }

    #[test]
    fn approximations_are_close_and_never_nan_at_zero() {
        for x in [0.01f32, 0.5, 1.0, 3.0, 100.0] {
            assert!((rcp_lo(x) * x - 1.0).abs() < 0.13, "1/{x}");
            assert!((rsq_lo(x) * x.sqrt() - 1.0).abs() < 0.1, "1/√{x}");
        }
        // Как на видеокарте: у нуля — огромное конечное число, а не бесконечность.
        assert!(rcp_lo(0.0).is_finite() && rcp_lo(0.0) > 1e37);
        assert_eq!(0.0 * rcp_lo(0.0), 0.0);
    }

    #[test]
    fn flat_picture_stays_flat() {
        let src = vec![[0.3, 0.6, 0.9]; 16 * 9];
        for c in easu(&src, 16, 9, 37, 21) {
            for ch in 0..3 {
                assert!((c[ch] - [0.3, 0.6, 0.9][ch]).abs() < 1e-5, "{c:?}");
            }
        }
    }

    /// Без каймы: каждый пиксель между самым тёмным и самым светлым из четырёх
    /// ближайших точек картинки.
    #[test]
    fn no_halo_beyond_the_four_nearest_points() {
        let (sw, sh, dw, dh) = (12u32, 10u32, 29u32, 23u32);
        let src: Vec<[f32; 3]> = (0..sw * sh)
            .map(|i| {
                let (x, y) = (i % sw, i / sw);
                let v = if (x + 2 * y) % 5 < 2 { 4.0 } else { 0.1 };
                [v, v * 0.5, (x as f32) * 0.1]
            })
            .collect();
        let out = easu(&src, sw, sh, dw, dh);
        let fetch = |x: i32, y: i32| {
            src[(y.clamp(0, sh as i32 - 1) as u32 * sw + x.clamp(0, sw as i32 - 1) as u32) as usize]
        };
        for y in 0..dh {
            for x in 0..dw {
                let px = (x as f32 + 0.5) * sw as f32 / dw as f32 - 0.5;
                let py = (y as f32 + 0.5) * sh as f32 / dh as f32 - 0.5;
                let (fx, fy) = (px.floor() as i32, py.floor() as i32);
                let near = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| fetch(fx + a, fy + b));
                let c = out[(y * dw + x) as usize];
                for ch in 0..3 {
                    let lo = near.iter().map(|q| q[ch]).fold(f32::INFINITY, f32::min);
                    let hi = near.iter().map(|q| q[ch]).fold(f32::NEG_INFINITY, f32::max);
                    assert!(c[ch] >= lo && c[ch] <= hi, "({x}, {y}) канал {ch}: {c:?}");
                }
            }
        }
    }

    /// Резче простого смешивания: косой перепад растянут вдвое, а промежуточных пикселей
    /// меньше, чем у двух ближайших смешанных соседей.
    #[test]
    fn diagonal_edge_is_sharper_than_bilinear() {
        let (sw, sh) = (16u32, 16u32);
        let src: Vec<[f32; 3]> = (0..sw * sh)
            .map(|i| {
                let (x, y) = ((i % sw) as f32, (i / sw) as f32);
                let v = if x + 0.5 * y > 10.0 { 1.0 } else { 0.0 };
                [v; 3]
            })
            .collect();
        let (dw, dh) = (2 * sw, 2 * sh);
        let fsr = easu(&src, sw, sh, dw, dh);
        let mut mid_fsr = 0;
        let mut mid_bilinear = 0;
        for y in 4..dh - 4 {
            for x in 4..dw - 4 {
                let px = (x as f32 + 0.5) * 0.5 - 0.5;
                let py = (y as f32 + 0.5) * 0.5 - 0.5;
                let (fx, fy) = (px.floor(), py.floor());
                let (ax, ay) = (px - fx, py - fy);
                let v =
                    |dx: f32, dy: f32| src[((fy + dy) as u32 * sw + (fx + dx) as u32) as usize][0];
                let bl = (v(0.0, 0.0) * (1.0 - ax) + v(1.0, 0.0) * ax) * (1.0 - ay)
                    + (v(0.0, 1.0) * (1.0 - ax) + v(1.0, 1.0) * ax) * ay;
                let mid = |c: f32| c > 0.15 && c < 0.85;
                mid_bilinear += usize::from(mid(bl));
                mid_fsr += usize::from(mid(fsr[(y * dw + x) as usize][0]));
            }
        }
        assert!(
            mid_fsr < mid_bilinear,
            "FSR {mid_fsr}, смешивание {mid_bilinear}"
        );
    }
}
