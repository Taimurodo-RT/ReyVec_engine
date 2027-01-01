//! Что рисует интерфейс (Ар.5г): прямоугольники, буквы, картинки и живые фоны списка
//! рисования экрана. Разбирает и раскладывает экран `reyvec-ui`, рисует видеокарта
//! (`reyvec-gpu`); графика знает только эти данные ([`UiPaint`]), а не экран.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Сколько чисел настроек у эффекта (`fx_numbers` в шейдере): договор файла эффекта
/// (`reyvec-fx`) и видеокарты.
pub const EFFECT_NUMBERS: usize = 6;

static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

/// Что рисовать: прямоугольник со скруглением и обводкой или букву из атласа.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QuadKind {
    Block {
        /// Скругление углов в пикселях окна.
        radius: f32,
        /// Толщина обводки в пикселях окна (0 — без обводки).
        border: f32,
        /// Цвет обводки: линейный, прозрачность не умножена.
        border_color: [f32; 4],
        /// Градиент (И.6а): цвет на другом конце и угол в радианах (0 — сверху вниз,
        /// π/2 — слева направо); `None` — заливка одним цветом.
        gradient: Option<([f32; 4], f32)>,
    },
    /// Мягкая тень или свечение (И.6а): скруглённый прямоугольник `rect`, размытый на
    /// `blur` пикселей окна наружу и внутрь края. Рисуется шире `rect` на `blur`.
    Shadow { radius: f32, blur: f32 },
    /// Живой фон (И.6г): `effect` — номер в [`UiPaint::effects`]; рисует его своя
    /// программа видеокарты. `color` — белый с прозрачностью блока.
    ///
    /// `numbers` и `tint` (Эф.1) — настройки из шапки файла эффекта: по умолчанию, поверх
    /// названные в экране; в шейдере — `fx_numbers`, `fx_tint`.
    Effect {
        effect: u32,
        radius: f32,
        numbers: [f32; EFFECT_NUMBERS],
        tint: [f32; 3],
    },
    /// Картинка (И.6б): `image` — номер в [`UiPaint::images`], `uv` — её часть в долях
    /// (у рамки из девяти частей — своя часть на каждый прямоугольник), `radius` —
    /// скругление углов (у частей рамки 0). `color` — множитель (белый с прозрачностью).
    Image {
        image: u32,
        uv: [f32; 4],
        radius: f32,
    },
    Glyph {
        /// Прямоугольник буквы в пикселях атласа: левый, верхний, правый, нижний.
        uv: [f32; 4],
        /// Обводка, тень, свечение (ТК.2): насколько буква толще и насколько размыт её
        /// край, в пикселях атласа (не больше `reyvec_text::MAX_GROW` вместе). У самой
        /// буквы оба 0. Как считать покрытие — `reyvec_text::cover`.
        grow: f32,
        soft: f32,
        /// Наклон `{i}` (ТК.3): сдвиг вправо на пиксель высоты над строкой и где строка
        /// (y окна). Без наклона `[0, 0]`.
        skew: [f32; 2],
        /// Свой эффект шейдером `{fx=имя}` (ТК.7б): номер в [`UiPaint::effects`]; `None` —
        /// обычная буква.
        effect: Option<u32>,
        /// Номер буквы в блоке: эффекту, чтобы буквы двигались не все разом.
        index: u32,
    },
}

/// Один прямоугольник списка рисования.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiQuad {
    /// В пикселях окна, (0, 0) — левый верхний угол: левый, верхний, правый, нижний.
    pub rect: [f32; 4],
    /// Цвет заливки или буквы: линейный, прозрачность не умножена.
    pub color: [f32; 4],
    pub kind: QuadKind,
    /// Что из прямоугольника видно (И.8б): часть внутри `clip`, пиксели окна. У блоков
    /// вне прокрутки — [`NO_CLIP`].
    pub clip: [f32; 4],
    /// Поворот (И.11ж, `.rotate`): прямоугольник и `clip` — как без поворота, а на окне
    /// точка `p` встаёт в [`turn_point`]. Без поворота — [`NO_TURN`].
    pub turn: Turn,
}

/// Поворот со сдвигом в пикселях окна: `[cos, sin, x, y]`, точка `p` переходит в
/// `(cos·px − sin·py + x, sin·px + cos·py + y)` (y вниз: положительный угол — по часовой).
/// С увеличением `.scale(k)` (АН.1) первые два — `k·cos`, `k·sin`: видеокарта считает
/// так же.
pub type Turn = [f32; 4];

/// Без поворота.
pub const NO_TURN: Turn = [1.0, 0.0, 0.0, 0.0];

/// Куда поворот `t` переносит точку `p`.
pub fn turn_point(t: Turn, p: [f32; 2]) -> [f32; 2] {
    [
        t[0] * p[0] - t[1] * p[1] + t[2],
        t[1] * p[0] + t[0] * p[1] + t[3],
    ]
}

/// Откуда поворот `t` перенёс точку `p` (обратный поворот).
pub fn unturn_point(t: Turn, p: [f32; 2]) -> [f32; 2] {
    let (x, y) = (p[0] - t[2], p[1] - t[3]);
    // С увеличением (АН.1) обратное ещё делится на квадрат увеличения.
    let k2 = (t[0] * t[0] + t[1] * t[1]).max(1e-12);
    [(t[0] * x + t[1] * y) / k2, (-t[1] * x + t[0] * y) / k2]
}

/// Поворот на `degrees` по часовой стрелке вокруг точки `c`.
pub fn turn_about(degrees: f32, c: [f32; 2]) -> Turn {
    let (s, k) = degrees.to_radians().sin_cos();
    [
        k,
        s,
        c[0] - (k * c[0] - s * c[1]),
        c[1] - (s * c[0] + k * c[1]),
    ]
}

/// Поворот на `degrees` и увеличение в `scale` раз вокруг точки `c` (АН.1).
pub fn turn_scale_about(degrees: f32, scale: f32, c: [f32; 2]) -> Turn {
    let (s, k) = degrees.to_radians().sin_cos();
    let (s, k) = (s * scale, k * scale);
    [
        k,
        s,
        c[0] - (k * c[0] - s * c[1]),
        c[1] - (s * c[0] + k * c[1]),
    ]
}

/// «Видно всё»: `clip` блоков вне прокрутки.
pub const NO_CLIP: [f32; 4] = [-1.0e9, -1.0e9, 1.0e9, 1.0e9];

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

/// Живой фон (И.6г) для видеокарты: ключ (по тексту файла: тот же текст — та же
/// собранная программа), путь от папки `ui/` для сообщений об ошибках, текст программы
/// и строки `#define` настроек из шапки, которые видеокарта ставит перед текстом.
#[derive(Debug, PartialEq)]
pub struct UiShader {
    pub key: u64,
    pub path: String,
    pub source: String,
    pub prelude: String,
}

/// Слой интерфейса для видеокарты: прямоугольники снизу вверх и то, на что ссылаются
/// [`QuadKind::Image`] и [`QuadKind::Effect`] (номера — места в этих списках). Берётся у
/// списка рисования экрана (`UiDraw::paint`).
#[derive(Clone, Copy, Debug, Default)]
pub struct UiPaint<'a> {
    pub quads: &'a [UiQuad],
    pub images: &'a [Arc<UiImage>],
    pub effects: &'a [Arc<UiShader>],
}

impl UiPaint<'_> {
    /// Рисовать нечего.
    pub fn is_empty(&self) -> bool {
        self.quads.is_empty()
    }
}
