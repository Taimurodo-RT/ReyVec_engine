//! Картинки интерфейса (И.6б): `.background(image("images/icon.png"))` и рамка из
//! девяти частей `.background(frame("images/plate.png", slice: 12))`.
//!
//! Вид блока ([`crate::model::Look`]) хранит не путь, а короткий номер картинки
//! ([`ImageId`]): так вид остаётся простым значением, которое легко копировать и плавно
//! менять. Номер выдаёт общий для программы список путей ([`intern`]). Пиксели читает
//! [`crate::UiScreen`] из папки экрана и отдаёт видеокарте в [`crate::UiDraw::images`].

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Номер картинки: путь от папки `ui/`, как он написан в файле.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImageId(pub u32);

static PATHS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

/// Номер картинки по пути; один путь — всегда один номер.
pub fn intern(path: &str) -> ImageId {
    let mut paths = PATHS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = paths.iter().position(|p| p == path) {
        return ImageId(i as u32);
    }
    paths.push(path.to_owned());
    ImageId((paths.len() - 1) as u32)
}

/// Путь картинки по номеру.
pub fn path(id: ImageId) -> String {
    let paths = PATHS.lock().unwrap_or_else(|e| e.into_inner());
    paths.get(id.0 as usize).cloned().unwrap_or_default()
}

/// Как блок показывает картинку.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageUse {
    pub id: ImageId,
    /// Рамка из девяти частей: ширина края в пикселях картинки. Края рисуются этой же
    /// шириной в пикселях экрана 1920×1080, углы не растягиваются; 0 — картинка
    /// растягивается целиком.
    pub slice: f32,
    /// Векторный рисунок SVG (`shape("…")`, И.6в): рисуется под размер блока на экране,
    /// вписанным с сохранением пропорций.
    pub vector: bool,
    /// Ролик (`video("videos/intro.webm")`, Вд.2): кадры кладёт игра через
    /// [`crate::UiScreen::set_video_frame`], сам экран файл не читает.
    pub video: bool,
    /// Как картинка ложится в блок (`image("…", fit: contain)`, Нв.1).
    pub fit: Fit,
}

/// Как картинка ложится в блок другой формы.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// Растянуть на весь блок (как было всегда).
    #[default]
    Stretch,
    /// Закрыть весь блок без искажений, лишнее срезать (фон сцены).
    Cover,
    /// Целиком внутри блока без искажений, по середине.
    Contain,
    /// Целиком внутри блока, стоит на его нижнем краю (персонаж на сцене).
    Stand,
}

impl Fit {
    pub const WORDS: [(&'static str, Fit); 4] = [
        ("stretch", Fit::Stretch),
        ("cover", Fit::Cover),
        ("contain", Fit::Contain),
        ("stand", Fit::Stand),
    ];

    pub fn of_word(w: &str) -> Option<Fit> {
        Fit::WORDS.iter().find(|(n, _)| *n == w).map(|(_, f)| *f)
    }

    /// Где рисовать картинку размером `size` в блоке `rect` и какую её часть (uv).
    pub fn place(self, rect: [f32; 4], size: [u32; 2]) -> ([f32; 4], [f32; 4]) {
        let full = [0.0, 0.0, 1.0, 1.0];
        let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
        if self == Fit::Stretch || w <= 0.0 || h <= 0.0 || size[0] == 0 || size[1] == 0 {
            return (rect, full);
        }
        let ratio = size[0] as f32 / size[1] as f32;
        if self == Fit::Cover {
            // Какая доля картинки видна по ширине и по высоте.
            let (u, v) = if w / h > ratio {
                (1.0, (ratio * h / w).min(1.0))
            } else {
                ((w / h / ratio).min(1.0), 1.0)
            };
            let (u0, v0) = ((1.0 - u) / 2.0, (1.0 - v) / 2.0);
            return (rect, [u0, v0, u0 + u, v0 + v]);
        }
        let (iw, ih) = if w / h > ratio {
            (h * ratio, h)
        } else {
            (w, w / ratio)
        };
        let x0 = rect[0] + (w - iw) / 2.0;
        let y0 = if self == Fit::Stand {
            rect[3] - ih
        } else {
            rect[1] + (h - ih) / 2.0
        };
        ([x0, y0, x0 + iw, y0 + ih], full)
    }
}

/// Расширения роликов — как `reyvec_video::VIDEO_EXTENSIONS` (интерфейс от службы видео
/// не зависит, поэтому список повторён здесь).
pub const VIDEO_EXTENSIONS: &[&str] = &["webm", "mkv", "mp4", "m4v", "mov"];

/// Файл ролика по расширению.
pub fn is_video(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, e)| VIDEO_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// `loop: true` или `loop: false` у `video(…)`.
pub fn is_loop_arg(a: &crate::syntax::Arg) -> bool {
    a.name.as_deref() == Some("loop")
        && matches!(&a.value, crate::syntax::Value::Name(v) if v == "true" || v == "false")
}

/// Как показывать ролик (`video("…", loop: true)`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoUse {
    /// С конца — снова с начала.
    pub looped: bool,
}

/// Прочитанная картинка: RGBA по 8 бит, цвета sRGB, прозрачность не умножена.
#[derive(Debug, PartialEq)]
pub struct UiImage {
    /// Растёт с каждым чтением: видеокарта по нему понимает, что картинка новая.
    pub key: u64,
    /// Постоянный номер потока кадров (Вд.2): у всех кадров одного ролика один и тот же,
    /// `None` у обычных картинок. По нему видеокарта заливает новый кадр в ту же текстуру,
    /// а `key` по-прежнему растёт с каждым кадром.
    pub stream: Option<u64>,
    pub size: [u32; 2],
    pub pixels: Vec<u8>,
    /// Рисовать без сглаживания: пиксельная графика остаётся чёткой (настройка
    /// импорта `filter: pixel` в записке `.rset` рядом с файлом).
    pub pixel: bool,
}

impl UiImage {
    /// Картинка из готовых пикселей (`width * height * 4` байт).
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Arc<Self> {
        Arc::new(Self {
            key: NEXT_KEY.fetch_add(1, Ordering::Relaxed),
            stream: None,
            size: [width, height],
            pixels,
            pixel: false,
        })
    }

    /// Та же картинка с настройками импорта: `pixel` — рисовать без сглаживания,
    /// `max_side` — уменьшить так, чтобы большая сторона была не длиннее.
    pub fn imported(self: Arc<Self>, pixel: bool, max_side: Option<u32>) -> Arc<Self> {
        let [w, h] = self.size;
        let (size, pixels) = match max_side {
            Some(max) if max > 0 && w.max(h) > max => {
                let k = f64::from(max) / f64::from(w.max(h));
                let nw = ((f64::from(w) * k).round() as u32).max(1);
                let nh = ((f64::from(h) * k).round() as u32).max(1);
                ([nw, nh], shrink(&self.pixels, [w, h], [nw, nh]))
            }
            _ if pixel == self.pixel => return self,
            _ => (self.size, self.pixels.clone()),
        };
        Arc::new(Self {
            key: NEXT_KEY.fetch_add(1, Ordering::Relaxed),
            stream: None,
            size,
            pixels,
            pixel,
        })
    }

    /// Читает PNG. Серые, палитровые и без прозрачности тоже подходят.
    pub fn decode_png(bytes: &[u8]) -> Result<Arc<Self>, String> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| "картинка слишком большая".to_owned())?;
        let mut buf = vec![0; size];
        let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(info.buffer_size());
        let (w, h) = (info.width, info.height);
        let pixels = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::Rgb => buf
                .chunks_exact(3)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => buf
                .chunks_exact(2)
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => {
                return Err("палитра не развернулась в цвета".into());
            }
        };
        if w == 0 || h == 0 || pixels.len() != (w * h * 4) as usize {
            return Err(format!("странный размер {w}×{h}"));
        }
        Ok(Self::new(w, h, pixels))
    }
}

/// Девять частей рамки: для каждой — где она на экране и где в картинке (доли 0…1).
/// `rect` — блок в пикселях окна, `edge` — ширина края на экране (уже в пикселях окна),
/// `slice` и `size` — край и размер картинки в её пикселях. Части нулевой ширины
/// пропускаются; край не шире половины блока.
pub fn nine_parts(
    rect: [f32; 4],
    edge: f32,
    slice: f32,
    size: [u32; 2],
) -> Vec<([f32; 4], [f32; 4])> {
    let [l, t, r, b] = rect;
    let e = edge.min((r - l) * 0.5).min((b - t) * 0.5).max(0.0);
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let (su, sv) = ((slice / w).min(0.5), (slice / h).min(0.5));
    let xs = [l, l + e, r - e, r];
    let ys = [t, t + e, b - e, b];
    let us = [0.0, su, 1.0 - su, 1.0];
    let vs = [0.0, sv, 1.0 - sv, 1.0];
    let mut out = Vec::with_capacity(9);
    for j in 0..3 {
        for i in 0..3 {
            if xs[i + 1] - xs[i] <= 0.0 || ys[j + 1] - ys[j] <= 0.0 {
                continue;
            }
            out.push((
                [xs[i], ys[j], xs[i + 1], ys[j + 1]],
                [us[i], vs[j], us[i + 1], vs[j + 1]],
            ));
        }
    }
    out
}

/// Живой фон (И.6г): текст программы из файла игры. Собирает её видеокарта
/// (`reyvec-gpu`), здесь только прочитанный файл.
#[derive(Debug, PartialEq)]
pub struct UiEffect {
    /// По тексту файла: тот же текст — тот же ключ, и видеокарта берёт уже собранную
    /// программу (сборка slangc — доли секунды на каждый эффект); правка файла — новый
    /// ключ, программа собирается заново.
    pub key: u64,
    /// Путь от папки `ui/`, как в файле экрана: для сообщений об ошибках.
    pub path: String,
    pub source: String,
    /// Настройки из шапки файла (Эф.1, [`crate::effect`]); шапка с ошибкой — пустые.
    pub spec: crate::effect::EffectSpec,
    /// Ошибка шапки: экран показывает её, а эффект рисуется без настроек.
    pub spec_error: Option<String>,
}

impl UiEffect {
    pub fn new(path: &str, source: String) -> Arc<Self> {
        let (spec, spec_error) = match crate::effect::EffectSpec::parse(&source) {
            Ok(s) => (s, None),
            Err(e) => (Default::default(), Some(e)),
        };
        Arc::new(Self {
            key: effect_key(&source),
            path: path.to_owned(),
            source,
            spec,
            spec_error,
        })
    }

    /// Строки `#define` настроек — их видеокарта ставит перед текстом файла.
    pub fn prelude(&self) -> String {
        crate::effect::prelude(&self.spec)
    }
}

/// Ключ живого фона по тексту его файла. Старший бит поднят: с ключами картинок
/// (счётчик с 1) не совпадает.
fn effect_key(source: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut h);
    h.finish() | (1 << 63)
}

/// Векторный рисунок SVG, разобранный один раз.
pub struct UiVector {
    tree: resvg::usvg::Tree,
}

impl std::fmt::Debug for UiVector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.tree.size();
        write!(f, "UiVector({}×{})", s.width(), s.height())
    }
}

impl UiVector {
    /// Ширина к высоте рисунка.
    pub fn aspect(&self) -> f32 {
        let s = self.tree.size();
        if s.height() > 0.0 {
            s.width() / s.height()
        } else {
            1.0
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Arc<Self>, String> {
        let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default())
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(Self { tree }))
    }

    /// Рисунок в картинку `width`×`height` пикселей: вписан по середине, пропорции те же.
    /// Это работа процессора один раз на размер: при том же размере окна картинка берётся
    /// готовой.
    pub fn raster(&self, width: u32, height: u32) -> Arc<UiImage> {
        let (w, h) = (width.max(1), height.max(1));
        let Some(mut pixmap) = resvg::tiny_skia::Pixmap::new(w, h) else {
            return UiImage::new(1, 1, vec![0; 4]);
        };
        let size = self.tree.size();
        let k = (w as f32 / size.width()).min(h as f32 / size.height());
        let dx = (w as f32 - size.width() * k) * 0.5;
        let dy = (h as f32 - size.height() * k) * 0.5;
        let t = resvg::tiny_skia::Transform::from_scale(k, k).post_translate(dx, dy);
        resvg::render(&self.tree, t, &mut pixmap.as_mut());
        // tiny-skia хранит цвет, умноженный на прозрачность; картинкам интерфейса нужен
        // простой.
        let mut pixels = pixmap.take();
        for p in pixels.chunks_exact_mut(4) {
            let a = u32::from(p[3]);
            if a > 0 && a < 255 {
                for c in &mut p[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        UiImage::new(w, h, pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_path_one_number() {
        let a = intern("images/a.png");
        assert_eq!(intern("images/a.png"), a);
        assert_ne!(intern("images/b.png"), a);
        assert_eq!(path(a), "images/a.png");
    }

    #[test]
    fn nine_parts_keep_corners() {
        // Блок 100×40, край 10, картинка 32×32 с краем 8.
        let parts = nine_parts([0.0, 0.0, 100.0, 40.0], 10.0, 8.0, [32, 32]);
        assert_eq!(parts.len(), 9);
        assert_eq!(parts[0], ([0.0, 0.0, 10.0, 10.0], [0.0, 0.0, 0.25, 0.25]));
        assert_eq!(
            parts[4],
            ([10.0, 10.0, 90.0, 30.0], [0.25, 0.25, 0.75, 0.75])
        );
        assert_eq!(parts[8].0, [90.0, 30.0, 100.0, 40.0]);
        // Блок ниже двух краёв: края сжимаются до половины, середины по высоте нет.
        let thin = nine_parts([0.0, 0.0, 100.0, 12.0], 10.0, 8.0, [32, 32]);
        assert_eq!(thin.len(), 6);
        assert_eq!(thin[0].0, [0.0, 0.0, 6.0, 6.0]);
    }

    #[test]
    fn svg_is_fitted_into_the_block() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <rect width="10" height="10" fill="#FF0000"/></svg>"##;
        let v = UiVector::parse(svg).unwrap();
        // Блок шире рисунка: квадрат по середине, по бокам пусто.
        let img = v.raster(40, 20);
        assert_eq!(img.size, [40, 20]);
        let px = |x: usize, y: usize| &img.pixels[(y * 40 + x) * 4..(y * 40 + x) * 4 + 4];
        assert_eq!(px(20, 10), [255, 0, 0, 255]);
        assert_eq!(px(2, 10)[3], 0);
        assert!(UiVector::parse(b"<svg").is_err());
    }

    #[test]
    fn png_of_any_kind_becomes_rgba() {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 2, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        }
        let img = UiImage::decode_png(&bytes).unwrap();
        assert_eq!(img.size, [2, 1]);
        assert_eq!(img.pixels, vec![255, 0, 0, 255, 0, 0, 255, 255]);
        assert!(UiImage::decode_png(b"not png").is_err());
    }
}

/// Уменьшает картинку RGBA: каждая новая точка — среднее точек старой, которые она
/// накрыла. Цвет усредняется с весом прозрачности, чтобы у краёв не было тёмной каймы.
fn shrink(pixels: &[u8], from: [u32; 2], to: [u32; 2]) -> Vec<u8> {
    let (fw, fh) = (from[0] as usize, from[1] as usize);
    let (tw, th) = (to[0] as usize, to[1] as usize);
    let mut out = Vec::with_capacity(tw * th * 4);
    for y in 0..th {
        let (y0, y1) = (y * fh / th, ((y + 1) * fh).div_ceil(th).min(fh));
        for x in 0..tw {
            let (x0, x1) = (x * fw / tw, ((x + 1) * fw).div_ceil(tw).min(fw));
            let (mut rgb, mut alpha, mut n) = ([0u64; 3], 0u64, 0u64);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let p = &pixels[(sy * fw + sx) * 4..][..4];
                    let a = u64::from(p[3]);
                    for c in 0..3 {
                        rgb[c] += u64::from(p[c]) * a;
                    }
                    alpha += a;
                    n += 1;
                }
            }
            for c in rgb {
                out.push((c + alpha / 2).checked_div(alpha).unwrap_or(0) as u8);
            }
            out.push(((alpha + n / 2) / n.max(1)) as u8);
        }
    }
    out
}

#[cfg(test)]
mod import_tests {
    use super::*;

    #[test]
    fn import_settings_shrink_and_mark_pixel_art() {
        // 4×2: слева красное непрозрачное, справа прозрачное синее.
        let mut pixels = Vec::new();
        for _ in 0..2 {
            pixels.extend([255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 255, 0]);
        }
        let img = UiImage::new(4, 2, pixels);
        let same = img.clone().imported(false, Some(8));
        assert!(Arc::ptr_eq(&img, &same), "меньше предела — та же картинка");
        let small = img.clone().imported(true, Some(2));
        assert_eq!(small.size, [2, 1]);
        assert!(small.pixel && small.key != img.key);
        assert_eq!(small.pixels, [255, 0, 0, 255, 0, 0, 0, 0]);
        // Одна точка: цвет только от непрозрачных, прозрачность — средняя.
        let one = img.clone().imported(false, Some(1));
        assert_eq!(one.size, [1, 1]);
        assert_eq!(one.pixels, [255, 0, 0, 128]);
        let sharp = img.imported(true, None);
        assert!(sharp.pixel && sharp.size == [4, 2]);
    }

    #[test]
    fn fit_keeps_the_picture_proportions() {
        // Блок 200×100, картинка квадратная.
        let rect = [0.0, 0.0, 200.0, 100.0];
        let (r, uv) = Fit::Stretch.place(rect, [10, 10]);
        assert_eq!((r, uv), (rect, [0.0, 0.0, 1.0, 1.0]));
        let (r, _) = Fit::Contain.place(rect, [10, 10]);
        assert_eq!(r, [50.0, 0.0, 150.0, 100.0]);
        // Высокий персонаж в широком блоке стоит на нижнем краю.
        let (r, _) = Fit::Stand.place([0.0, 0.0, 100.0, 300.0], [10, 20]);
        assert_eq!(r, [0.0, 100.0, 100.0, 300.0]);
        // Фон закрывает весь блок, сверху и снизу срезано поровну.
        let (r, uv) = Fit::Cover.place(rect, [10, 10]);
        assert_eq!(r, rect);
        assert_eq!(uv, [0.0, 0.25, 1.0, 0.75]);
    }
}
