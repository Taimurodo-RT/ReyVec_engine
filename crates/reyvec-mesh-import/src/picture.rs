//! Картинки материалов: движок читает из `.glb` только PNG и JPEG, остальное переводится
//! в PNG. PSD (Photoshop) читается здесь же: берётся готовая сведённая картинка.

use std::io::Cursor;

use image::{DynamicImage, ImageFormat, RgbImage, imageops::FilterType};

/// Какие картинки умеем читать (маленькими буквами).
pub const EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "tga", "bmp", "tif", "tiff", "psd", "webp",
];

/// Больше этого по стороне движок всё равно уменьшит (`MAX_TEXTURE_SIZE`).
const MAX_SIDE: u32 = 2048;

/// Ширина и высота картинки PNG или JPEG.
pub fn size(data: &[u8]) -> Option<[u32; 2]> {
    let reader = image::ImageReader::new(std::io::Cursor::new(data));
    let (w, h) = reader.with_guessed_format().ok()?.into_dimensions().ok()?;
    Some([w, h])
}

/// Картинка для glTF: содержимое и его вид (`image/png` или `image/jpeg`).
pub fn for_gltf(data: Vec<u8>) -> Result<(Vec<u8>, &'static str), String> {
    let picture = match image::guess_format(&data) {
        Ok(ImageFormat::Png) => return Ok((data, "image/png")),
        Ok(ImageFormat::Jpeg) => return Ok((data, "image/jpeg")),
        Ok(format) => image::load_from_memory_with_format(&data, format).map_err(|e| e.to_string()),
        Err(_) if data.starts_with(b"8BPS") => psd(&data),
        // У TGA нет подписи в начале: пробуем последним.
        Err(_) => image::load_from_memory_with_format(&data, ImageFormat::Tga)
            .map_err(|_| "незнакомый вид картинки".to_string()),
    }?;
    // Прозрачность не нужна: движок её у моделей не читает.
    let mut picture = DynamicImage::ImageRgb8(picture.to_rgb8());
    if picture.width().max(picture.height()) > MAX_SIDE {
        picture = picture.resize(MAX_SIDE, MAX_SIDE, FilterType::Triangle);
    }
    let mut out = Cursor::new(Vec::new());
    picture
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok((out.into_inner(), "image/png"))
}

/// Сведённая картинка PSD: 8 бит, RGB или серая, без сжатия или PackBits.
fn psd(data: &[u8]) -> Result<DynamicImage, String> {
    let short = || "файл PSD обрывается".to_string();
    let u16_at = |at: usize| -> Result<usize, String> {
        let b = data.get(at..at + 2).ok_or_else(short)?;
        Ok(usize::from(u16::from_be_bytes([b[0], b[1]])))
    };
    let u32_at = |at: usize| -> Result<usize, String> {
        let b = data.get(at..at + 4).ok_or_else(short)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let (channels, h, w) = (u16_at(12)?, u32_at(14)?, u32_at(18)?);
    let (depth, mode) = (u16_at(22)?, u16_at(24)?);
    let used = match mode {
        1 => 1,
        3 => 3,
        _ => return Err("PSD не в RGB".into()),
    };
    if u16_at(4)? != 1 || depth != 8 || channels < used {
        return Err("PSD не с 8 битами на цвет".into());
    }
    if w == 0 || h == 0 || w > 30_000 || h > 30_000 {
        return Err("у PSD неверный размер".into());
    }
    // Три раздела перед картинкой: палитра, ресурсы, слои.
    let mut at = 26;
    for _ in 0..3 {
        at += 4 + u32_at(at)?;
    }
    let packed = match u16_at(at)? {
        0 => false,
        1 => true,
        _ => return Err("сжатие PSD не поддерживается".into()),
    };
    at += 2;
    let mut planes = Vec::new();
    if packed {
        let mut line = at + channels * h * 2;
        for y in 0..used * h {
            let size = u16_at(at + y * 2)?;
            let packed = data.get(line..line + size).ok_or_else(short)?;
            line += size;
            let start = planes.len();
            unpack(packed, &mut planes, start + w);
            planes.resize(start + w, 0);
        }
    } else {
        planes.extend_from_slice(data.get(at..at + used * w * h).ok_or_else(short)?);
    }
    let picture = RgbImage::from_fn(w as u32, h as u32, |x, y| {
        let i = y as usize * w + x as usize;
        image::Rgb(std::array::from_fn(|k| planes[k.min(used - 1) * w * h + i]))
    });
    Ok(DynamicImage::ImageRgb8(picture))
}

/// PackBits: строка, сжатая повторами; `end` — длиннее `out` не станет.
fn unpack(mut data: &[u8], out: &mut Vec<u8>, end: usize) {
    while let Some((&n, rest)) = data.split_first() {
        if out.len() >= end {
            break;
        }
        data = match n {
            0..=127 => {
                let (run, rest) = rest.split_at((usize::from(n) + 1).min(rest.len()));
                out.extend_from_slice(run);
                rest
            }
            128 => rest,
            _ => match rest.split_first() {
                Some((&v, rest)) => {
                    out.extend(std::iter::repeat_n(v, 257 - usize::from(n)));
                    rest
                }
                None => rest,
            },
        };
    }
    out.truncate(end);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tga_becomes_png() {
        let mut tga = Cursor::new(Vec::new());
        RgbImage::from_pixel(4, 2, image::Rgb([200, 100, 50]))
            .write_to(&mut tga, ImageFormat::Tga)
            .unwrap();
        let (png, kind) = for_gltf(tga.into_inner()).unwrap();
        assert_eq!(kind, "image/png");
        let back = image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!(back.dimensions(), (4, 2));
        assert_eq!(back.get_pixel(3, 1).0, [200, 100, 50]);
    }

    #[test]
    fn psd_plain_and_packed() {
        let head = |packed: u8| {
            let mut f = b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\0\x01\0\0\0\x03\0\x08\0\x03".to_vec();
            f.extend([0; 12]);
            f.extend([0, packed]);
            f
        };
        let mut plain = head(0);
        plain.extend([1, 2, 3, 4, 5, 6, 7, 8, 9]);
        // Красный — три одинаковых, зелёный и синий — как есть.
        let mut packed = head(1);
        packed.extend([0, 2, 0, 4, 0, 4]);
        packed.extend([254, 9, 2, 4, 5, 6, 2, 7, 8, 9]);
        for (file, first) in [(plain, [1, 4, 7]), (packed, [9, 4, 7])] {
            let (png, _) = for_gltf(file).unwrap();
            let p = image::load_from_memory(&png).unwrap().to_rgb8();
            assert_eq!(p.dimensions(), (3, 1));
            assert_eq!(p.get_pixel(0, 0).0, first);
        }
        assert!(for_gltf(b"8BPS\0\x01".to_vec()).is_err());
        assert!(for_gltf(vec![7; 5]).is_err());
    }
}
