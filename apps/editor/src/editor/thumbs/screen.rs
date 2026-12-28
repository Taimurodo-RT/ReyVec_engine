//! Миниатюра экрана интерфейса `.rui` (А.11): экран раскладывается под окно 1920×1080,
//! как в игре (`UiScreen::draw`), и его список рисования закрашивается на процессоре:
//! блоки со скруглением, обводкой и градиентом, буквы из атласа, картинки. Живые фоны
//! и поворот не считаются: это узнаваемый вид экрана, а не точный кадр.

use std::path::Path;

use reyvec_ui::{QuadKind, UiDraw, UiScreen};

use super::{Picture, SIZE};

/// Под какое окно раскладывается экран.
const VIEW: [f32; 2] = [1920.0, 1080.0];
/// Фон за экраном (линейный): тёмный, как сцена без мира.
const BACK: [f32; 3] = [0.012, 0.013, 0.018];
/// Пробы на точку по стороне.
const SUB: usize = 2;

/// Снять миниатюру экрана `.rui`.
pub(crate) fn screen(path: &Path) -> Result<Picture, String> {
    Ok(laid(path, SIZE as usize * SUB)?.picture())
}

/// Большой снимок экрана для просмотра: 16:9 шириной `w`, без полей, одна проба на точку.
pub(crate) fn screen_big(path: &Path, w: usize) -> Result<super::Frame, String> {
    let c = laid(path, w)?;
    let rgba =
        c.px.iter()
            .flat_map(|v| [to_srgb8(v[0]), to_srgb8(v[1]), to_srgb8(v[2]), 255])
            .collect();
    Ok(super::Frame {
        w: c.w,
        h: c.h,
        rgba,
    })
}

/// Разложить экран под окно 1920×1080 и закрасить в холст шириной `w`.
fn laid(path: &Path, w: usize) -> Result<Canvas, String> {
    let dir = path.parent().ok_or("нет папки")?;
    let name = path.file_name().ok_or("нет имени")?.to_string_lossy();
    // Слова — на главном языке проекта, как во вкладке «Интерфейс».
    let lang_dir = crate::editor::ui_screens::lang_dir(dir);
    let texts = lang_dir
        .is_dir()
        .then(|| reyvec_ui::lang::Texts::load(&lang_dir, "ru").ok())
        .flatten();
    let before = reyvec_ui::Before {
        lang: texts.as_ref().map(|_| "ru"),
        texts,
        ..reyvec_ui::Before::default()
    };
    let mut s = UiScreen::load_before(dir, &name, None, before).map_err(|e| e.to_string())?;
    let (draw, atlas) = s.draw_with_atlas(VIEW);
    let (aw, ah) = atlas.size();
    Ok(Canvas::paint(
        draw,
        atlas.pixels(),
        [aw as usize, ah as usize],
        w,
    ))
}

/// Холст с пробами: экран 16:9 по ширине квадрата, сверху и снизу поля.
struct Canvas {
    w: usize,
    h: usize,
    /// Пикселей холста на пиксель окна.
    k: f32,
    px: Vec<[f32; 3]>,
}

impl Canvas {
    fn paint(draw: &UiDraw, atlas: &[u8], asize: [usize; 2], w: usize) -> Self {
        let h = (w as f32 * VIEW[1] / VIEW[0]).round() as usize;
        let mut c = Canvas {
            w,
            h,
            k: w as f32 / VIEW[0],
            px: vec![BACK; w * h],
        };
        for q in &draw.quads {
            let clip = q.clip;
            match q.kind {
                QuadKind::Block {
                    radius,
                    border,
                    border_color,
                    gradient,
                } => c.block(
                    q.rect,
                    clip,
                    radius,
                    q.color,
                    border,
                    border_color,
                    gradient,
                ),
                QuadKind::Shadow { radius, blur } => {
                    let r = q.rect;
                    let grow = blur * 0.5;
                    let mut col = q.color;
                    col[3] *= 0.4;
                    c.block(
                        [r[0] - grow, r[1] - grow, r[2] + grow, r[3] + grow],
                        clip,
                        radius + grow,
                        col,
                        0.0,
                        [0.0; 4],
                        None,
                    );
                }
                QuadKind::Effect { radius, .. } => {
                    let mut col = [0.08, 0.06, 0.12, q.color[3]];
                    col[3] = col[3].min(1.0);
                    c.block(q.rect, clip, radius, col, 0.0, [0.0; 4], None);
                }
                QuadKind::Image { image, uv, radius } => {
                    let img = draw.images.get(image as usize);
                    c.image(q.rect, clip, radius, q.color, uv, img.map(|i| &**i));
                }
                QuadKind::Glyph { uv, grow, soft, .. } => {
                    c.glyph(q.rect, clip, q.color, uv, [grow, soft], atlas, asize)
                }
            }
        }
        c
    }

    /// Пробы холста внутри прямоугольника окна `r` и `clip`: (x, y) холста и точка окна.
    fn spots(&self, r: [f32; 4], clip: [f32; 4]) -> Vec<(usize, usize, [f32; 2])> {
        let l = r[0].max(clip[0]) * self.k;
        let t = r[1].max(clip[1]) * self.k;
        let rr = r[2].min(clip[2]) * self.k;
        let b = r[3].min(clip[3]) * self.k;
        if rr <= l || b <= t {
            return Vec::new();
        }
        let x0 = l.floor().max(0.0) as usize;
        let x1 = (rr.ceil() as usize).min(self.w);
        let y0 = t.floor().max(0.0) as usize;
        let y1 = (b.ceil() as usize).min(self.h);
        let mut out = Vec::with_capacity((x1.saturating_sub(x0)) * (y1.saturating_sub(y0)));
        for y in y0..y1 {
            for x in x0..x1 {
                let p = [(x as f32 + 0.5) / self.k, (y as f32 + 0.5) / self.k];
                if p[0] >= r[0].max(clip[0])
                    && p[0] < r[2].min(clip[2])
                    && p[1] >= r[1].max(clip[1])
                    && p[1] < r[3].min(clip[3])
                {
                    out.push((x, y, p));
                }
            }
        }
        out
    }

    fn put(&mut self, x: usize, y: usize, c: [f32; 4]) {
        let a = c[3].clamp(0.0, 1.0);
        let d = &mut self.px[y * self.w + x];
        for i in 0..3 {
            d[i] = d[i] * (1.0 - a) + c[i] * a;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn block(
        &mut self,
        r: [f32; 4],
        clip: [f32; 4],
        radius: f32,
        color: [f32; 4],
        border: f32,
        border_color: [f32; 4],
        gradient: Option<([f32; 4], f32)>,
    ) {
        let mid = [(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5];
        let half = [(r[2] - r[0]) * 0.5, (r[3] - r[1]) * 0.5];
        let rad = radius.min(half[0]).min(half[1]).max(0.0);
        for (x, y, p) in self.spots(r, clip) {
            let d = rounded(p, mid, half, rad);
            if d > 0.0 {
                continue;
            }
            let mut col = color;
            if let Some((other, angle)) = gradient {
                let dir = [angle.sin(), angle.cos()];
                let reach = (half[0] * dir[0]).abs() + (half[1] * dir[1]).abs();
                let t = (((p[0] - mid[0]) * dir[0] + (p[1] - mid[1]) * dir[1]) / reach.max(1e-3)
                    * 0.5
                    + 0.5)
                    .clamp(0.0, 1.0);
                for i in 0..4 {
                    col[i] = color[i] * (1.0 - t) + other[i] * t;
                }
            }
            if border > 0.0 && d > -border {
                col = border_color;
            }
            self.put(x, y, col);
        }
    }

    fn image(
        &mut self,
        r: [f32; 4],
        clip: [f32; 4],
        radius: f32,
        tint: [f32; 4],
        uv: [f32; 4],
        img: Option<&reyvec_ui::image::UiImage>,
    ) {
        let mid = [(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5];
        let half = [(r[2] - r[0]) * 0.5, (r[3] - r[1]) * 0.5];
        let rad = radius.min(half[0]).min(half[1]).max(0.0);
        for (x, y, p) in self.spots(r, clip) {
            if rounded(p, mid, half, rad) > 0.0 {
                continue;
            }
            let col = match img {
                Some(i) if i.size[0] > 0 && i.size[1] > 0 => {
                    let fx = (p[0] - r[0]) / (r[2] - r[0]).max(1e-3);
                    let fy = (p[1] - r[1]) / (r[3] - r[1]).max(1e-3);
                    let u = uv[0] + (uv[2] - uv[0]) * fx;
                    let v = uv[1] + (uv[3] - uv[1]) * fy;
                    let ix = ((u * i.size[0] as f32) as usize).min(i.size[0] as usize - 1);
                    let iy = ((v * i.size[1] as f32) as usize).min(i.size[1] as usize - 1);
                    let o = (iy * i.size[0] as usize + ix) * 4;
                    match i.pixels.get(o..o + 4) {
                        Some(c) => [
                            to_linear(c[0]) * tint[0],
                            to_linear(c[1]) * tint[1],
                            to_linear(c[2]) * tint[2],
                            f32::from(c[3]) / 255.0 * tint[3],
                        ],
                        None => [0.3, 0.3, 0.3, tint[3]],
                    }
                }
                _ => [0.2, 0.2, 0.22, tint[3] * 0.6],
            };
            self.put(x, y, col);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn glyph(
        &mut self,
        r: [f32; 4],
        clip: [f32; 4],
        color: [f32; 4],
        uv: [f32; 4],
        [grow, soft]: [f32; 2],
        atlas: &[u8],
        asize: [usize; 2],
    ) {
        if asize[0] == 0 || asize[1] == 0 || atlas.len() < asize[0] * asize[1] * 4 {
            return;
        }
        // Пикселей холста на пиксель атласа: так край поля переводится в пиксели.
        let scale = (r[2] - r[0]) * self.k / (uv[2] - uv[0]).max(1e-3);
        for (x, y, p) in self.spots(r, clip) {
            let fx = (p[0] - r[0]) / (r[2] - r[0]).max(1e-3);
            let fy = (p[1] - r[1]) / (r[3] - r[1]).max(1e-3);
            let u = (uv[0] + (uv[2] - uv[0]) * fx - 0.5).clamp(0.0, asize[0] as f32 - 1.0);
            let v = (uv[1] + (uv[3] - uv[1]) * fy - 0.5).clamp(0.0, asize[1] as f32 - 1.0);
            let (x0, y0) = (u as usize, v as usize);
            let (x1, y1) = ((x0 + 1).min(asize[0] - 1), (y0 + 1).min(asize[1] - 1));
            let (tx, ty) = (u - x0 as f32, v - y0 as f32);
            let at = |xx: usize, yy: usize, c: usize| {
                f32::from(atlas[(yy * asize[0] + xx) * 4 + c]) / 255.0
            };
            let mut m = [0.0f32; 4];
            for (ch, o) in m.iter_mut().enumerate() {
                let top = at(x0, y0, ch) * (1.0 - tx) + at(x1, y0, ch) * tx;
                let bot = at(x0, y1, ch) * (1.0 - tx) + at(x1, y1, ch) * tx;
                *o = top * (1.0 - ty) + bot * ty;
            }
            // Как видеокарта (ТК.2): обводка и размытие — по честному расстоянию.
            let a = reyvec_text::cover(m, reyvec_text::RANGE * scale, grow, soft);
            if a > 0.0 {
                self.put(x, y, [color[0], color[1], color[2], color[3] * a]);
            }
        }
    }

    /// Квадрат `SIZE`: холст по ширине, по середине высоты.
    fn picture(&self) -> Picture {
        let n = SIZE as usize;
        let hh = self.h / SUB;
        let top = (n - hh) / 2;
        let mut rgba = vec![0u8; n * n * 4];
        for y in 0..hh {
            for x in 0..n {
                let mut s = [0.0f32; 3];
                for dy in 0..SUB {
                    for dx in 0..SUB {
                        let v = self.px[(y * SUB + dy) * self.w + x * SUB + dx];
                        s = [s[0] + v[0], s[1] + v[1], s[2] + v[2]];
                    }
                }
                let o = ((top + y) * n + x) * 4;
                for i in 0..3 {
                    rgba[o + i] = to_srgb8(s[i] / (SUB * SUB) as f32);
                }
                rgba[o + 3] = 255;
            }
        }
        Picture { size: SIZE, rgba }
    }
}

/// Расстояние со знаком от точки до скруглённого прямоугольника (отрицательное внутри).
fn rounded(p: [f32; 2], mid: [f32; 2], half: [f32; 2], r: f32) -> f32 {
    let q = [
        (p[0] - mid[0]).abs() - (half[0] - r),
        (p[1] - mid[1]).abs() - (half[1] - r),
    ];
    let out = (q[0].max(0.0).powi(2) + q[1].max(0.0).powi(2)).sqrt();
    out + q[0].max(q[1]).min(0.0) - r
}

fn to_linear(c: u8) -> f32 {
    let s = f32::from(c) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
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
