//! Ячейки сохранений (Нв.3в): несколько сохранений игры рядом, у каждого картинка кадра,
//! строка и когда сохранились.
//!
//! Ячейка `n` — три файла в папке сохранений игры: `slot-n.ron` (то же сохранение, что
//! F5), `slot-n.png` (картинка) и `slot-n.txt` (строка для игрока). Картинку собирает
//! процессор из кадра новеллы — фона и портретов, как их ставит экран разговора, — а не
//! снимком окна: в миг сохранения на экране меню. Без кадра новеллы картинки нет.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Сколько ячеек показывает меню.
pub(crate) const SLOTS: usize = 6;
/// Размер картинки ячейки.
pub(crate) const THUMB: [u32; 2] = [320, 180];

/// Что игрок видит о ячейке.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SlotInfo {
    pub used: bool,
    /// Полный путь картинки; пусто — картинки нет.
    pub picture: String,
    /// Строка: реплика на экране или имя уровня.
    pub text: String,
    /// Когда сохранились: «только что», «5 мин назад», «вчера», «23.12.2026».
    pub when: String,
}

/// Файл сохранения ячейки `n` (с 1) в папке `dir`.
pub(crate) fn save_path(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("slot-{n}.ron"))
}

fn picture_path(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("slot-{n}.png"))
}

fn text_path(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("slot-{n}.txt"))
}

/// Все ячейки папки `dir` по порядку.
pub(crate) fn read_all(dir: &Path) -> Vec<SlotInfo> {
    let now = SystemTime::now();
    (1..=SLOTS)
        .map(|n| {
            let Ok(meta) = std::fs::metadata(save_path(dir, n)) else {
                return SlotInfo::default();
            };
            let picture = picture_path(dir, n);
            let age = meta
                .modified()
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .map_or(0, |d| d.as_secs());
            let when = meta
                .modified()
                .map_or(String::new(), |t| when_words(t, age));
            SlotInfo {
                used: true,
                // Полный путь: экран ищет картинку без своей папки только так.
                picture: if picture.is_file() {
                    std::path::absolute(&picture)
                        .unwrap_or(picture)
                        .to_string_lossy()
                        .into_owned()
                } else {
                    String::new()
                },
                text: std::fs::read_to_string(text_path(dir, n))
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                when,
            }
        })
        .collect()
}

/// Строка и картинка ячейки рядом с её сохранением. Картинки нет — прежняя убирается,
/// чтобы ячейка не показывала чужой кадр.
/// Записать текстовый файл, создав папку.
pub(crate) fn write_text(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

pub(crate) fn write_extras(dir: &Path, n: usize, text: &str, thumb: Option<&[u8]>) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        tracing::warn!("ячейка {n}: {e}");
        return;
    }
    if let Err(e) = std::fs::write(text_path(dir, n), text) {
        tracing::warn!("ячейка {n}: {e}");
    }
    let picture = picture_path(dir, n);
    match thumb {
        Some(rgba) => {
            let image = reyvec_gpu::FrameImage {
                width: THUMB[0],
                height: THUMB[1],
                rgba: rgba.to_vec(),
            };
            if let Err(e) = crate::snapshot::save_png(&picture, &image) {
                tracing::warn!("картинка ячейки {n}: {e}");
            }
        }
        None => {
            let _ = std::fs::remove_file(&picture);
        }
    }
}

/// Когда сохранились, словами: свежее — сколько назад, старое — датой.
fn when_words(at: SystemTime, age: u64) -> String {
    match age {
        0..60 => "только что".into(),
        60..3_600 => format!("{} мин назад", age / 60),
        3_600..86_400 => format!("{} ч назад", age / 3_600),
        86_400..172_800 => "вчера".into(),
        _ => {
            let days = at
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() / 86_400) as i64;
            let (y, m, d) = civil(days);
            format!("{d:02}.{m:02}.{y}")
        }
    }
}

/// Дата по числу дней от 1970-01-01 (Говард Хиннант, «chrono-compatible algorithms»).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Картинка RGBA, прочитанная из файла.
struct Picture {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

/// Читает PNG любого вида (палитра, серый, 16 бит) в RGBA по 8 бит.
fn read_png(path: &Path) -> Option<Picture> {
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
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
        png::ColorType::Indexed => return None,
    };
    Some(Picture {
        w: info.width,
        h: info.height,
        rgba,
    })
}

/// Картинка ячейки из кадра новеллы: фон на весь кадр с обрезкой краёв, портреты слева,
/// в середине и справа в рост — как в стандартном экране разговора (34 % ширины, 92 %
/// высоты, по нижнему краю). Пустой путь или файл не PNG пропускаются; нет ничего —
/// `None`.
pub(crate) fn thumb(background: &str, people: [&str; 3]) -> Option<Vec<u8>> {
    let [w, h] = THUMB;
    let mut out = vec![0u8; (w * h * 4) as usize];
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    let mut any = false;
    let png = |p: &str| {
        (!p.is_empty() && p.to_ascii_lowercase().ends_with(".png"))
            .then(|| read_png(Path::new(p)))
            .flatten()
    };
    if let Some(bg) = png(background) {
        // Как `Fit::Cover`: заполнить кадр, лишнее срезать поровну.
        let s = (w as f32 / bg.w as f32).max(h as f32 / bg.h as f32);
        let (dw, dh) = (bg.w as f32 * s, bg.h as f32 * s);
        draw(
            &mut out,
            &bg,
            [(w as f32 - dw) / 2.0, (h as f32 - dh) / 2.0, dw, dh],
        );
        any = true;
    }
    let (bw, bh) = (w as f32 * 0.34, h as f32 * 0.92);
    for (i, p) in people.iter().enumerate() {
        let Some(pic) = png(p) else { continue };
        // Как `Fit::Stand`: в рост по высоте рамки, по нижнему краю.
        let s = (bh / pic.h as f32).min(bw / pic.w as f32);
        let (dw, dh) = (pic.w as f32 * s, pic.h as f32 * s);
        let box_x = match i {
            0 => 0.0,
            1 => (w as f32 - bw) / 2.0,
            _ => w as f32 - bw,
        };
        draw(
            &mut out,
            &pic,
            [box_x + (bw - dw) / 2.0, h as f32 - dh, dw, dh],
        );
        any = true;
    }
    any.then_some(out)
}

/// Рисует `pic` в прямоугольник `[x, y, ширина, высота]` картинки ячейки: ближайший
/// пиксель (картинка маленькая) и смешение по прозрачности.
fn draw(out: &mut [u8], pic: &Picture, rect: [f32; 4]) {
    let [w, h] = THUMB;
    let [x0, y0, rw, rh] = rect;
    if rw <= 0.0 || rh <= 0.0 {
        return;
    }
    let xs = (x0.max(0.0) as u32)..((x0 + rw).min(w as f32).ceil() as u32);
    let ys = (y0.max(0.0) as u32)..((y0 + rh).min(h as f32).ceil() as u32);
    for y in ys {
        let v = ((y as f32 + 0.5 - y0) / rh * pic.h as f32) as u32;
        if v >= pic.h {
            continue;
        }
        for x in xs.clone() {
            let u = ((x as f32 + 0.5 - x0) / rw * pic.w as f32) as u32;
            if u >= pic.w {
                continue;
            }
            let s = ((v * pic.w + u) * 4) as usize;
            let d = ((y * w + x) * 4) as usize;
            let a = u32::from(pic.rgba[s + 3]);
            for c in 0..3 {
                let src = u32::from(pic.rgba[s + c]);
                let dst = u32::from(out[d + c]);
                out[d + c] = ((src * a + dst * (255 - a)) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_file(dir: &Path, name: &str, w: u32, h: u32, rgba: [u8; 4]) -> String {
        let path = dir.join(name);
        let image = reyvec_gpu::FrameImage {
            width: w,
            height: h,
            rgba: rgba.repeat((w * h) as usize),
        };
        crate::snapshot::save_png(&path, &image).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn at(rgba: &[u8], x: u32, y: u32) -> [u8; 3] {
        let i = ((y * THUMB[0] + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    }

    /// Фон закрывает весь кадр, портрет слева стоит внизу, справа пусто — виден фон.
    #[test]
    fn the_thumb_is_the_novel_shot() {
        let dir = std::env::temp_dir().join(format!("reyvec-slots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bg = png_file(&dir, "bg.png", 96, 54, [10, 100, 20, 255]);
        let man = png_file(&dir, "man.png", 30, 60, [200, 50, 50, 255]);
        let t = thumb(&bg, [&man, "", "net.png"]).expect("кадр есть");
        assert_eq!(at(&t, 0, 0), [10, 100, 20], "угол — фон");
        assert_eq!(at(&t, 54, 175), [200, 50, 50], "низ слева — портрет");
        assert_eq!(at(&t, 54, 5), [10, 100, 20], "над портретом — фон");
        assert_eq!(at(&t, 300, 175), [10, 100, 20], "справа никого");
        assert!(thumb("", ["", "", ""]).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Ячейки: пустая, затем сохранённая со строкой и картинкой; без кадра картинка уходит.
    #[test]
    fn a_slot_keeps_its_text_and_picture() {
        let dir = std::env::temp_dir().join(format!("reyvec-slots-rw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(read_all(&dir).iter().all(|s| !s.used));
        std::fs::write(save_path(&dir, 2), "(сохранение)").unwrap();
        let pic = vec![128u8; (THUMB[0] * THUMB[1] * 4) as usize];
        write_extras(&dir, 2, "Тише. Слышишь?", Some(&pic));
        let all = read_all(&dir);
        assert_eq!(all.len(), SLOTS);
        assert!(!all[0].used && all[1].used);
        assert_eq!(all[1].text, "Тише. Слышишь?");
        assert_eq!(all[1].when, "только что");
        assert!(all[1].picture.ends_with("slot-2.png"));
        write_extras(&dir, 2, "Уровень", None);
        assert_eq!(read_all(&dir)[1].picture, "");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dates_are_counted_from_1970() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_810), (2026, 12, 23));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }
}
