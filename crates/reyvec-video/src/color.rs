//! Перевод кадра из YUV в RGBA на процессоре — эталон для шейдера (Вд.4).
//!
//! Формулы — из стандартов BT.601 и BT.709. Цвет 4:2:0 берётся у ближайшей точки
//! плоскости цвета (без сглаживания): так же будет делать первый вариант шейдера.

use crate::{Chroma, Matrix, Picture};

/// Коэффициенты: R = Y + rv·V, G = Y − gu·U − gv·V, B = Y + bu·U.
struct Coeffs {
    rv: f32,
    gu: f32,
    gv: f32,
    bu: f32,
}

/// Коэффициенты по долям красного `kr` и синего `kb` в яркости.
const fn coeffs(kr: f32, kb: f32) -> Coeffs {
    let kg = 1.0 - kr - kb;
    Coeffs {
        rv: 2.0 * (1.0 - kr),
        gu: 2.0 * (1.0 - kb) * kb / kg,
        gv: 2.0 * (1.0 - kr) * kr / kg,
        bu: 2.0 * (1.0 - kb),
    }
}

const BT709: Coeffs = coeffs(0.2126, 0.0722);
const BT601: Coeffs = coeffs(0.299, 0.114);

/// Какая формула на деле: «не сказано» — по высоте кадра, как в плеерах.
pub(crate) fn resolve(matrix: Matrix, height: u32) -> Matrix {
    match matrix {
        Matrix::Unknown if height >= 720 => Matrix::Bt709,
        Matrix::Unknown => Matrix::Bt601,
        m => m,
    }
}

/// Таблицы на 256 значений в фиксированной точке (×65536): формула считается заранее для
/// каждого байта, а на точку остаются три сложения. Так кадр 1080p переводится в разы быстрее,
/// чем с дробными числами на каждой точке, а ответ тот же с точностью до округления.
struct Tables {
    y: [i32; 256],
    rv: [i32; 256],
    gu: [i32; 256],
    gv: [i32; 256],
    bu: [i32; 256],
}

const ONE: f32 = 65536.0;

impl Tables {
    fn new(c: &Coeffs, full_range: bool) -> Self {
        // Телевизионный размах: яркость 16–235, цвет 16–240 вокруг 128.
        let (y_off, y_mul, c_mul) = if full_range {
            (0.0, 1.0, 1.0)
        } else {
            (16.0, 255.0 / 219.0, 255.0 / 224.0)
        };
        let fixed = |v: f32| (v * ONE).round() as i32;
        let mut t = Self {
            y: [0; 256],
            rv: [0; 256],
            gu: [0; 256],
            gv: [0; 256],
            bu: [0; 256],
        };
        for i in 0..256 {
            let yy = (i as f32 - y_off) * y_mul;
            let cc = (i as f32 - 128.0) * c_mul;
            // Половинка для округления — сразу в яркость.
            t.y[i] = fixed(yy + 0.5);
            t.rv[i] = fixed(c.rv * cc);
            t.gu[i] = fixed(c.gu * cc);
            t.gv[i] = fixed(c.gv * cc);
            t.bu[i] = fixed(c.bu * cc);
        }
        t
    }
}

#[inline]
fn byte(v: i32) -> u8 {
    (v >> 16).clamp(0, 255) as u8
}

pub(crate) fn yuv_to_rgba(p: &Picture, out: &mut [u8]) {
    let (w, h) = (p.width as usize, p.height as usize);
    assert_eq!(
        out.len(),
        w * h * 4,
        "массив под кадр {w}×{h} не того размера"
    );
    let (cw, _) = p.chroma.plane_size(p.width, p.height);
    let cw = cw as usize;
    let (sx, sy) = match p.chroma {
        Chroma::Yuv420 => (1, 1),
        Chroma::Yuv422 => (1, 0),
        Chroma::Yuv444 | Chroma::Gray => (0, 0),
    };
    let matrix = resolve(p.matrix, p.height);
    let c = if matrix == Matrix::Bt601 {
        BT601
    } else {
        BT709
    };
    let t = Tables::new(&c, p.full_range);
    for (row, (ys, px)) in
        p.y.chunks_exact(w)
            .zip(out.chunks_exact_mut(w * 4))
            .enumerate()
            .take(h)
    {
        if p.chroma == Chroma::Gray {
            for (&y, px) in ys.iter().zip(px.chunks_exact_mut(4)) {
                let g = byte(t.y[y as usize]);
                px.copy_from_slice(&[g, g, g, 255]);
            }
            continue;
        }
        let us = &p.u[(row >> sy) * cw..][..cw];
        let vs = &p.v[(row >> sy) * cw..][..cw];
        for (col, (&y, px)) in ys.iter().zip(px.chunks_exact_mut(4)).enumerate() {
            let (u, v) = (us[col >> sx] as usize, vs[col >> sx] as usize);
            let yy = t.y[y as usize];
            if matrix == Matrix::Identity {
                // Плоскости — это G, B, R; размах тот же, что у яркости.
                px.copy_from_slice(&[byte(t.y[v]), byte(yy), byte(t.y[u]), 255]);
                continue;
            }
            px.copy_from_slice(&[
                byte(yy + t.rv[v]),
                byte(yy - t.gu[u] - t.gv[v]),
                byte(yy + t.bu[u]),
                255,
            ]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(y: u8, u: u8, v: u8, matrix: Matrix, full_range: bool) -> Picture {
        Picture {
            time: 0.0,
            timestamp: 0,
            width: 2,
            height: 2,
            chroma: Chroma::Yuv420,
            matrix,
            full_range,
            bit_depth: 8,
            y: vec![y; 4],
            u: vec![u],
            v: vec![v],
        }
    }

    #[test]
    fn grey_and_extremes() {
        // Телевизионные чёрный и белый — это 16 и 235.
        assert_eq!(
            &picture(16, 128, 128, Matrix::Bt709, false).to_rgba()[..4],
            &[0, 0, 0, 255]
        );
        assert_eq!(
            &picture(235, 128, 128, Matrix::Bt709, false).to_rgba()[..4],
            &[255, 255, 255, 255]
        );
        assert_eq!(
            &picture(128, 128, 128, Matrix::Bt601, true).to_rgba()[..4],
            &[128, 128, 128, 255]
        );
    }

    #[test]
    fn pure_colours_round_trip() {
        // Чистый красный в BT.709 (из таблиц стандарта): Y=63, U=102, V=240.
        let red = picture(63, 102, 240, Matrix::Bt709, false).to_rgba();
        assert!(red[0] > 250 && red[1] < 5 && red[2] < 5, "{:?}", &red[..4]);
        // Чистый синий в BT.601: Y=41, U=240, V=110.
        let blue = picture(41, 240, 110, Matrix::Bt601, false).to_rgba();
        assert!(
            blue[2] > 250 && blue[0] < 5 && blue[1] < 5,
            "{:?}",
            &blue[..4]
        );
    }

    #[test]
    fn unknown_matrix_follows_height() {
        assert_eq!(resolve(Matrix::Unknown, 1080), Matrix::Bt709);
        assert_eq!(resolve(Matrix::Unknown, 480), Matrix::Bt601);
        assert_eq!(resolve(Matrix::Bt601, 1080), Matrix::Bt601);
    }
}
