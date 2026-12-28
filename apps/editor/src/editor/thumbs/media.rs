//! Миниатюры остальных файлов (А.2): картинки, рисунки SVG, звук, шрифты, сетки glTF.
//!
//! Всё снимается тем же потоком миниатюр и лежит в той же `.thumbs`, что у моделей (Э.3):
//! квадрат [`SIZE`] с прозрачным фоном, перечитывается, только когда файл сохранили позже
//! снимка.
//!
//! - картинка — вписана целиком, мелкая (пиксельная) увеличена без размытия;
//! - рисунок SVG — растеризован в квадрат;
//! - звук — волна;
//! - шрифт — «Аа» его же буквами (буквы берутся из атласа MSDF `reyvec-text`, как в игре);
//! - сетка `.glb` / `.gltf` — общий вид сверху-сбоку, как у моделей, треугольники
//!   растеризуются на процессоре с запасом вдвое и уменьшаются (края без лесенки).

use std::path::Path;

use glam::{Vec2, Vec3};

use super::{Picture, SIZE};
use crate::editor::convert;

/// Цвет волны звука: как у вида «звук» в проводнике.
const SOUND: [u8; 3] = [250, 204, 21];
/// Цвет букв образца шрифта: как текст редактора.
const LETTERS: [u8; 3] = [230, 232, 238];

/// Снять миниатюру файла по его окончанию. `None` — это не картинка, звук, шрифт или
/// сетка (тогда снимает модель или сцену 3D [`super::render`]).
pub(crate) fn render(path: &Path) -> Option<Result<Picture, String>> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    Some(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "bmp" | "tga" | "gif" | "webp" => picture(path),
        "svg" => svg(path),
        "wav" | "ogg" | "mp3" | "flac" => sound(path),
        "ttf" | "otf" => font(path),
        "glb" | "gltf" => mesh(path),
        "webm" | "mkv" | "mp4" | "m4v" | "mov" => video(path),
        _ => return None,
    })
}

/// Виды файлов, у которых теперь есть миниатюра (по окончанию).
pub(crate) fn has_media_thumb(name: &str) -> bool {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(
        ext,
        "png"
            | "jpg"
            | "jpeg"
            | "bmp"
            | "tga"
            | "gif"
            | "webp"
            | "svg"
            | "wav"
            | "ogg"
            | "mp3"
            | "flac"
            | "ttf"
            | "otf"
            | "glb"
            | "gltf"
            | "webm"
            | "mkv"
            | "mp4"
            | "m4v"
            | "mov"
    )
}

/// Ролик (Вд.5): кадр с десятой доли длины (первый часто чёрный), вписан в квадрат, в углу
/// значок «играть». Не AV1 — ошибка с названием сжатия.
fn video(path: &Path) -> Result<Picture, String> {
    let frame = video_frame(path, None)?;
    let (w, h, rgba) = frame;
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("кадр не того размера")?;
    let img = image::DynamicImage::ImageRgba8(img).thumbnail(SIZE, SIZE);
    let rgba = img.to_rgba8();
    let mut pic = centered(rgba.width(), rgba.height(), rgba.as_raw());
    play_badge(&mut pic);
    Ok(pic)
}

/// Кадр ролика RGBA на секунде `at` (или с десятой доли длины): (ширина, высота, точки).
pub(crate) fn video_frame(path: &Path, at: Option<f64>) -> Result<(u32, u32, Vec<u8>), String> {
    let mut v = reyvec_app::video::Video::open(path).map_err(|e| e.to_string())?;
    let at = at.unwrap_or(v.info().duration * 0.1);
    if at > 0.0 {
        v.seek(at).map_err(|e| e.to_string())?;
    }
    let pic = match v.next_frame().map_err(|e| e.to_string())? {
        Some(p) => p,
        None => {
            v.seek(0.0).map_err(|e| e.to_string())?;
            v.next_frame()
                .map_err(|e| e.to_string())?
                .ok_or("в ролике нет кадров")?
        }
    };
    Ok((pic.width, pic.height, pic.to_rgba()))
}

/// Значок «играть» в левом нижнем углу: тёмный квадрат и белый треугольник.
fn play_badge(pic: &mut Picture) {
    let n = pic.size as usize;
    let side = n / 6;
    let (x0, y0) = (n / 24, n - n / 24 - side);
    for y in 0..side {
        for x in 0..side {
            let i = ((y0 + y) * n + x0 + x) * 4;
            let px = &mut pic.rgba[i..i + 4];
            // Треугольник остриём вправо в средней части квадрата.
            let (fx, fy) = (x as f32 / side as f32, y as f32 / side as f32);
            let inside = fx > 0.34 && fx < 0.74 && (fy - 0.5).abs() < (0.74 - fx) * 0.6;
            let c: [u8; 4] = if inside {
                [255, 255, 255, 255]
            } else {
                [20, 22, 28, 200]
            };
            let a = f32::from(c[3]) / 255.0;
            for k in 0..3 {
                px[k] = (f32::from(px[k]) * (1.0 - a) + f32::from(c[k]) * a) as u8;
            }
            px[3] = px[3].max(c[3]);
        }
    }
}

fn picture(path: &Path) -> Result<Picture, String> {
    use image::imageops::FilterType;
    let img = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let side = img.width().max(img.height()).max(1);
    let img = if side <= SIZE / 2 {
        // Мелкая картинка (часто пиксельная): целое увеличение без размытия.
        let k = SIZE / side;
        img.resize(img.width() * k, img.height() * k, FilterType::Nearest)
    } else {
        img.thumbnail(SIZE, SIZE)
    };
    let rgba = img.to_rgba8();
    Ok(centered(rgba.width(), rgba.height(), rgba.as_raw()))
}

/// Положить картинку `w`×`h` в середину прозрачного квадрата миниатюры.
fn centered(w: u32, h: u32, px: &[u8]) -> Picture {
    let n = SIZE as usize;
    let (w, h) = (w.min(SIZE) as usize, h.min(SIZE) as usize);
    let (x0, y0) = ((n - w) / 2, (n - h) / 2);
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..h {
        let src = &px[y * w * 4..(y + 1) * w * 4];
        let at = ((y0 + y) * n + x0) * 4;
        rgba[at..at + w * 4].copy_from_slice(src);
    }
    Picture { size: SIZE, rgba }
}

fn svg(path: &Path) -> Result<Picture, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let v = reyvec_ui::image::UiVector::parse(&bytes)?;
    let img = v.raster(SIZE, SIZE);
    Ok(Picture {
        size: SIZE,
        rgba: img.pixels.clone(),
    })
}

fn sound(path: &Path) -> Result<Picture, String> {
    let pcm = convert::read_sound(path)?;
    let n = SIZE as usize;
    // Столбик в два пикселя и пиксель зазора.
    let columns = n / 3;
    let wave = convert::wave(&pcm, columns);
    // Громкость по самому громкому месту: тихий звук тоже виден.
    let peak = wave
        .iter()
        .map(|[lo, hi]| lo.abs().max(hi.abs()))
        .fold(0.0f32, f32::max)
        .max(1e-3);
    let mut rgba = vec![0u8; n * n * 4];
    let mid = n as f32 * 0.5;
    let half = n as f32 * 0.36;
    for (c, [lo, hi]) in wave.iter().enumerate() {
        let top = (mid - hi / peak * half).floor().max(0.0) as usize;
        let bottom = (mid - lo / peak * half).ceil().min(n as f32 - 1.0) as usize;
        let bottom = bottom.max(top + 1);
        for y in top..=bottom.min(n - 1) {
            for x in c * 3..c * 3 + 2 {
                let i = (y * n + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[SOUND[0], SOUND[1], SOUND[2], 255]);
            }
        }
    }
    Ok(Picture { size: SIZE, rgba })
}

/// Что написать образцом шрифта: только то, что в нём есть. Не у каждого шрифта есть
/// кириллица и латиница: у знаков (Noto Symbols), смайликов и урезанного японского своё.
#[derive(Debug, PartialEq)]
pub(crate) struct FontSample {
    /// Две буквы для значка: «Аа», «Aa», «あア» или первые знаки шрифта.
    pub thumb: String,
    /// Строки для просмотра по пробелу.
    pub lines: Vec<String>,
}

/// Обычные строки просмотра шрифта (если их буквы есть в шрифте).
const SAMPLE_LINES: [&str; 3] = [
    "Съешь же ещё этих мягких французских булок, да выпей чаю",
    "The quick brown fox jumps over the lazy dog",
    "0123456789 !?.,:;()[] «»—",
];

/// Образец по буквам, которые есть в шрифте `bytes`.
pub(crate) fn font_sample(bytes: &[u8]) -> Option<FontSample> {
    use skrifa::MetadataProvider;
    let font = skrifa::FontRef::new(bytes).ok()?;
    let map = font.charmap();
    let has = |t: &str| {
        t.chars()
            .filter(|c| !c.is_whitespace())
            .all(|c| map.map(c).is_some())
    };
    let mut lines: Vec<String> = SAMPLE_LINES
        .iter()
        .filter(|l| has(l))
        .map(|l| (*l).to_owned())
        .collect();
    // Свои знаки шрифта: сначала не из ASCII (у значков и смайликов там только цифры).
    // Без управляющих, пробелов и знаков, что садятся на соседнюю букву (ударения,
    // дакутэн, выбор вида смайлика).
    let joining = |c: u32| {
        matches!(c, 0x0300..=0x036F | 0x200B..=0x200F | 0x20D0..=0x20FF | 0x3099..=0x309A
            | 0xFE00..=0xFE0F | 0xE0000..=0xE007F)
    };
    let printable = |c: &char| !c.is_control() && !c.is_whitespace() && !joining(u32::from(*c));
    let mut own: Vec<char> = map
        .mappings()
        .filter_map(|(c, _)| char::from_u32(c))
        .filter(|c| printable(c) && u32::from(*c) >= 0xA0)
        .take(64)
        .collect();
    if own.len() < 8 {
        own = map
            .mappings()
            .filter_map(|(c, _)| char::from_u32(c))
            .filter(printable)
            .take(64)
            .collect();
    }
    if lines.len() < 2 {
        lines.extend(own.chunks(16).map(|c| c.iter().collect::<String>()));
    }
    // Значок: кириллица, японская азбука, свои картинки-знаки (смайлики, затем прочие
    // знаки — не знаки препинания), латиница, иначе первые знаки шрифта.
    let pick = |range: std::ops::RangeInclusive<u32>| -> Option<String> {
        let found: String = map
            .mappings()
            .filter_map(|(c, _)| char::from_u32(c))
            .filter(|c| range.contains(&u32::from(*c)) && printable(c))
            .filter(|c| !matches!(u32::from(*c), 0x3000..=0x303F | 0xFF00..=0xFFEF))
            .take(2)
            .collect();
        (found.chars().count() == 2).then_some(found)
    };
    let thumb = has("Аа")
        .then(|| "Аа".to_owned())
        .or_else(|| pick(0x3041..=0x30FA))
        .or_else(|| pick(0x1F300..=0x1FAFF))
        .or_else(|| pick(0x2100..=0x2BFF))
        .or_else(|| has("Aa").then(|| "Aa".to_owned()))
        .or_else(|| (!own.is_empty()).then(|| own.iter().take(2).collect()))?;
    Some(FontSample { thumb, lines })
}

fn font(path: &Path) -> Result<Picture, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let sample = font_sample(&bytes).ok_or("в файле нет шрифта с буквами")?;
    let mut lib = reyvec_text::TextLibrary::new();
    let families = lib.add_font(bytes).map_err(|e| e.to_string())?;
    let family = families.first().ok_or("в файле нет шрифта")?.clone();
    let id = lib.add(reyvec_text::TextBlock::new(&sample.thumb, 100.0).family(family));
    let laid = lib.get(id).ok_or("буквы не разложились")?;
    let (w, h) = laid.size();
    if laid.glyphs.is_empty() || w <= 0.0 || h <= 0.0 {
        return Err(format!("в шрифте нет букв «{}»", sample.thumb));
    }
    let n = SIZE as usize;
    // Блок вписывается в 80 % квадрата.
    let k = (SIZE as f32 * 0.8) / w.max(h);
    let ox = (SIZE as f32 - w * k) * 0.5 - laid.bounds[0] * k;
    // y блока вверх, верх в нуле; на картинке вниз.
    let oy = (SIZE as f32 - h * k) * 0.5 + laid.bounds[3] * k;
    let atlas = lib.atlas();
    let (aw, ah) = atlas.size();
    let px = atlas.pixels();
    let sample = |u: f32, v: f32| -> [f32; 3] {
        // Чтение атласа между соседними точками.
        let x = (u - 0.5).clamp(0.0, aw as f32 - 1.0);
        let y = (v - 0.5).clamp(0.0, ah as f32 - 1.0);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(aw as usize - 1), (y0 + 1).min(ah as usize - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at =
            |x: usize, y: usize, c: usize| f32::from(px[(y * aw as usize + x) * 4 + c]) / 255.0;
        let mut out = [0.0; 3];
        for (c, o) in out.iter_mut().enumerate() {
            let top = at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx;
            let bot = at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx;
            *o = top * (1.0 - fy) + bot * fy;
        }
        out
    };
    let mut alpha = vec![0f32; n * n];
    for g in &laid.glyphs {
        let [l, t, r, b] = g.rect;
        let [ul, vt, ur, vb] = g.uv;
        let (x0, x1) = (ox + l * k, ox + r * k);
        let (y0, y1) = (oy - t * k, oy - b * k);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        // Пикселей экрана на пиксель атласа: так край поля переводится в пиксели.
        let scale = (x1 - x0) / (ur - ul).max(1e-3);
        for y in (y0.floor().max(0.0) as usize)..(y1.ceil().min(SIZE as f32) as usize) {
            for x in (x0.floor().max(0.0) as usize)..(x1.ceil().min(SIZE as f32) as usize) {
                let fx = ((x as f32 + 0.5) - x0) / (x1 - x0);
                let fy = ((y as f32 + 0.5) - y0) / (y1 - y0);
                if !(0.0..=1.0).contains(&fx) || !(0.0..=1.0).contains(&fy) {
                    continue;
                }
                let [r, g, b] = sample(ul + (ur - ul) * fx, vt + (vb - vt) * fy);
                let median = r.max(g).min(r.min(g).max(b));
                let a = ((median - 0.5) * reyvec_text::RANGE * scale + 0.5).clamp(0.0, 1.0);
                let i = y * n + x;
                alpha[i] = alpha[i].max(a);
            }
        }
    }
    let mut rgba = vec![0u8; n * n * 4];
    for (i, a) in alpha.iter().enumerate() {
        if *a > 0.0 {
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[
                LETTERS[0],
                LETTERS[1],
                LETTERS[2],
                (a * 255.0).round() as u8,
            ]);
        }
    }
    Ok(Picture { size: SIZE, rgba })
}

/// Треугольник сетки с цветом (линейным) и нормалями вершин.
struct Tri {
    p: [Vec3; 3],
    n: [Vec3; 3],
    color: Vec3,
    /// Вырез по прозрачности (листья, Мк.1): точки текстуры вершин, текстура и порог.
    cut: Option<([Vec2; 3], usize, f32)>,
}

fn mesh(path: &Path) -> Result<Picture, String> {
    // Размер миниатюре не важен (кадр по модели), а ось «вверх» из записки — важна.
    let z_up = matches!(
        reyvec_files::import::settings_of(path),
        Ok(Some(reyvec_files::import::ImportSettings::Mesh(m))) if m.up == reyvec_files::import::Up::Z
    );
    let model = reyvec_sdf::model3d::load_turned(path, 1.0, z_up)?;
    let mut tris = Vec::new();
    for part in &model.parts {
        // Цвет текстуры — её средний цвет (последний уровень уменьшения, одна точка).
        let tex = part
            .texture
            .and_then(|t| model.textures.get(t))
            .and_then(|t| t.levels.last())
            .filter(|l| l.len() >= 3)
            .map_or(Vec3::ONE, |l| {
                let lin = |c: u8| (f32::from(c) / 255.0).powf(2.2);
                Vec3::new(lin(l[0]), lin(l[1]), lin(l[2]))
            });
        let color = Vec3::from(part.color) * tex;
        // Стекло (Мк.3) на миниатюре не рисуется, если у модели есть что-то кроме него:
        // сквозь него видно то, что за ним.
        let glass = part.glass.is_some();
        for (i, p) in part.triangles.iter().enumerate() {
            let face = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            let n = part.normals.get(i).copied().unwrap_or([face; 3]);
            let cut = match (part.cutout, part.texture, part.uvs.get(i)) {
                (Some(c), Some(t), Some(uv)) => Some((*uv, t, c)),
                _ => None,
            };
            tris.push((
                glass,
                Tri {
                    p: *p,
                    n,
                    color,
                    cut,
                },
            ));
        }
    }
    let solid = tris.iter().any(|(glass, _)| !glass);
    let tris: Vec<Tri> = tris
        .into_iter()
        .filter(|(glass, _)| !glass || !solid)
        .map(|(_, t)| t)
        .collect();
    if tris.is_empty() {
        return Err("в сетке нет треугольников".into());
    }
    let (lo, hi) = tris.iter().flat_map(|t| t.p).fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(a, b), p| (a.min(p), b.max(p)),
    );
    let center = (lo + hi) * 0.5;
    let radius = ((hi - lo) * 0.5).length().max(1e-4);
    // Тот же общий вид, что у моделей (`super::render`).
    let dir = Vec3::new(0.55, -0.45, -0.70).normalize();
    let fov = 30f32.to_radians();
    let dist = radius / (fov * 0.5).sin() * 1.02;
    let eye = center - dir * dist;
    let right = dir.cross(Vec3::Y).normalize();
    let up = right.cross(dir);
    let light = Vec3::new(-0.45, 0.85, 0.35).normalize();
    let fill = Vec3::new(0.6, 0.25, -0.5).normalize();
    let half = (fov * 0.5).tan();
    // Снимаем вдвое крупнее и уменьшаем: края без лесенки.
    let big = SIZE as usize * 2;
    let project = |p: Vec3| -> Option<(Vec2, f32)> {
        let v = p - eye;
        let z = v.dot(dir);
        if z <= radius * 0.01 {
            return None;
        }
        let x = v.dot(right) / (z * half);
        let y = v.dot(up) / (z * half);
        Some((
            Vec2::new((x + 1.0) * 0.5 * big as f32, (1.0 - y) * 0.5 * big as f32),
            z,
        ))
    };
    let mut depth = vec![f32::MAX; big * big];
    let mut color = vec![Vec3::ZERO; big * big];
    let mut cover = vec![false; big * big];
    for t in &tris {
        let (Some(a), Some(b), Some(c)) = (project(t.p[0]), project(t.p[1]), project(t.p[2]))
        else {
            continue;
        };
        let area = (b.0 - a.0).perp_dot(c.0 - a.0);
        if area.abs() < 1e-9 {
            continue;
        }
        let min = a.0.min(b.0).min(c.0).max(Vec2::ZERO);
        let max = a.0.max(b.0).max(c.0).min(Vec2::splat(big as f32 - 1.0));
        if min.x > max.x || min.y > max.y {
            continue;
        }
        for y in min.y.floor() as usize..=max.y.ceil().min(big as f32 - 1.0) as usize {
            for x in min.x.floor() as usize..=max.x.ceil().min(big as f32 - 1.0) as usize {
                let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let w0 = (c.0 - b.0).perp_dot(q - b.0) / area;
                let w1 = (a.0 - c.0).perp_dot(q - c.0) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * a.1 + w1 * b.1 + w2 * c.1;
                let i = y * big + x;
                if z >= depth[i] {
                    continue;
                }
                // Прозрачная точка листа — дыра (ближайшая точка текстуры, без уменьшения).
                if let Some((uv, tex, cut)) = &t.cut
                    && let Some(texture) = model.textures.get(*tex)
                {
                    let q = uv[0] * w0 + uv[1] * w1 + uv[2] * w2;
                    let (w, h) = (texture.width.max(1), texture.height.max(1));
                    let tx = (q.x.rem_euclid(1.0) * w as f32) as u32 % w;
                    let ty = (q.y.rem_euclid(1.0) * h as f32) as u32 % h;
                    let alpha = texture.levels[0]
                        .get(((ty * w + tx) * 4 + 3) as usize)
                        .map_or(255, |a| *a);
                    if f32::from(alpha) / 255.0 < *cut {
                        continue;
                    }
                }
                depth[i] = z;
                let mut nrm = (t.n[0] * w0 + t.n[1] * w1 + t.n[2] * w2).normalize_or_zero();
                // Обе стороны грани освещены: смотрим на ту, что к камере.
                if nrm.dot(dir) > 0.0 {
                    nrm = -nrm;
                }
                let key = nrm.dot(light).max(0.0);
                let back = nrm.dot(fill).max(0.0) * 0.35;
                let sky = 0.25 + 0.15 * nrm.y.max(0.0);
                color[i] = t.color * (key * 0.95 + back + sky);
                cover[i] = true;
            }
        }
    }
    let n = SIZE as usize;
    let mut rgba = vec![0u8; n * n * 4];
    let srgb = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
    for y in 0..n {
        for x in 0..n {
            let mut sum = Vec3::ZERO;
            let mut k = 0.0;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = (y * 2 + dy) * big + x * 2 + dx;
                if cover[i] {
                    sum += color[i];
                    k += 1.0;
                }
            }
            if k > 0.0 {
                let c = sum / k;
                let i = (y * n + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[
                    srgb(c.x),
                    srgb(c.y),
                    srgb(c.z),
                    (k / 4.0 * 255.0) as u8,
                ]);
            }
        }
    }
    Ok(Picture { size: SIZE, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// Сколько точек миниатюры закрашено и не пустая ли середина.
    fn covered(p: &Picture) -> usize {
        p.rgba.chunks_exact(4).filter(|c| c[3] > 0).count()
    }

    #[test]
    fn every_media_kind_gets_a_picture() {
        let r = repo();
        for f in [
            "ui/images/anvil.png",
            "assets/svg/shapes.svg",
            "apps/editor/testdata/ton.mp3",
            "apps/editor/testdata/ton.flac",
            "engine-content/fonts/Inter-Regular.otf",
            "engine-content/fonts/JetBrainsMono-Regular.ttf",
            "scenes/3d/models/crate.glb",
            "scenes/3d/models/machine.glb",
        ] {
            let p = render(&r.join(f))
                .expect(f)
                .unwrap_or_else(|e| panic!("{f}: {e}"));
            assert_eq!(p.size, SIZE, "{f}");
            assert_eq!(p.rgba.len(), (SIZE * SIZE * 4) as usize, "{f}");
            let n = covered(&p);
            assert!(n > 500 && n < (SIZE * SIZE) as usize, "{f}: закрашено {n}");
            assert!(has_media_thumb(f), "{f}");
        }
        assert!(render(&r.join("CLAUDE.md")).is_none());
        assert!(render(&r.join("ui/images/anvil.png").with_extension("ttf")).is_some());
    }

    /// Записка «вверх смотрит Z» (А.14) ставит модель на ноги и на миниатюре.
    #[test]
    fn mesh_note_turns_the_thumbnail() {
        use reyvec_files::import::{ImportSettings, MeshSettings, Up};
        let dir = std::env::temp_dir().join(format!("reyvec-mesh-note-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let glb = dir.join("machine.glb");
        std::fs::copy(repo().join("scenes/3d/models/machine.glb"), &glb).unwrap();
        let plain = mesh(&glb).unwrap();
        let z_up = ImportSettings::Mesh(MeshSettings {
            scale: 1.0,
            up: Up::Z,
        });
        std::fs::write(
            reyvec_files::import::note_path(&glb),
            reyvec_files::import::to_text(&z_up),
        )
        .unwrap();
        let turned = mesh(&glb).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_ne!(plain.rgba, turned.rgba, "модель повернулась");
        assert!(covered(&turned) > 500);
    }

    /// Мк.1, Мк.3: у листьев на миниатюре дыры, стекло не закрывает то, что за ним.
    #[test]
    fn mesh_thumbnail_sees_through_leaves_and_glass() {
        let r = repo();
        let leaves = mesh(&r.join("scenes/3d/models/foliage.glb")).unwrap();
        assert!(covered(&leaves) > 500);
        // Модель только из стекла рисуется: иначе миниатюра была бы пустой.
        let glass = mesh(&r.join("scenes/3d/models/glass.glb")).unwrap();
        assert!(covered(&glass) > 500);
    }

    /// Вд.5: у ролика миниатюра — его кадр со значком «играть»; ролик не AV1 — ошибка
    /// с названием сжатия.
    #[test]
    fn video_gets_a_frame_thumbnail() {
        let r = repo();
        let p = render(&r.join("assets/video/proba-1080.webm"))
            .unwrap()
            .unwrap();
        assert_eq!(p.size, SIZE);
        let n = covered(&p);
        // 16:9 в квадрате: закрашено около 9/16 точек.
        assert!(n > (SIZE * SIZE) as usize / 2, "закрашено {n}");
        let e = render(&r.join("crates/reyvec-video/tests/data/h264.mp4"))
            .unwrap()
            .unwrap_err();
        assert!(e.contains("H.264") || e.contains("AV1"), "{e}");
        assert!(has_media_thumb("Ролик.WEBM"));
    }

    /// Все шрифты полки движка видны: и без кириллицы (знаки Noto, смайлики, урезанный
    /// японский) значок и просмотр пишут теми буквами, что в шрифте есть.
    #[test]
    fn every_engine_font_shows_its_own_letters() {
        let dir = repo().join("engine-content/fonts");
        let mut seen = 0;
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = e.path();
            let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("");
            if !matches!(ext, "ttf" | "otf") {
                continue;
            }
            seen += 1;
            let name = path.display().to_string();
            let sample = font_sample(&std::fs::read(&path).unwrap()).expect(&name);
            assert!(!sample.lines.is_empty(), "{name}");
            let pic = render(&path)
                .unwrap()
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(covered(&pic) > 50, "{name}: {}", sample.thumb);
        }
        assert!(seen >= 5, "шрифтов на полке: {seen}");
        let inter = font_sample(&std::fs::read(dir.join("Inter-Regular.otf")).unwrap()).unwrap();
        assert_eq!(inter.thumb, "Аа");
        assert_eq!(inter.lines.len(), SAMPLE_LINES.len());
        let jp = font_sample(&std::fs::read(dir.join("NotoSansJP-ui.ttf")).unwrap()).unwrap();
        assert_ne!(jp.thumb, "Аа", "{jp:?}");
    }

    #[test]
    fn small_picture_is_enlarged_without_blur_and_centered() {
        let dir = std::env::temp_dir().join(format!("reyvec-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("пиксели.png");
        let mut img = image::RgbaImage::new(4, 2);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.put_pixel(1, 0, image::Rgba([0, 0, 255, 255]));
        img.save(&f).unwrap();
        let p = render(&f).unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        // 4×2 → SIZE × SIZE/2, по q = SIZE/4 точки на пиксель, сверху и снизу по q строк пусто.
        let n = SIZE as usize;
        let q = n / 4;
        let at = |x: usize, y: usize| &p.rgba[(y * n + x) * 4..(y * n + x) * 4 + 4];
        assert_eq!(at(0, q - 1), [0, 0, 0, 0]);
        assert_eq!(at(0, q), [255, 0, 0, 255]);
        assert_eq!(at(q - 1, 2 * q - 1), [255, 0, 0, 255]);
        assert_eq!(at(q, q), [0, 0, 255, 255]);
        assert_eq!(at(0, 3 * q), [0, 0, 0, 0]);
    }

    #[test]
    fn sound_wave_and_font_letters_sit_in_the_middle() {
        let r = repo();
        let wave = render(&r.join("apps/editor/testdata/ton.mp3"))
            .unwrap()
            .unwrap();
        // Середина строки: столбик (две точки) и зазор (одна) по очереди.
        let n = SIZE as usize;
        let mid_row = &wave.rgba[(n / 2) * n * 4..(n / 2 + 1) * n * 4];
        let filled = mid_row.chunks_exact(4).filter(|c| c[3] == 255).count();
        assert!(filled > n / 2, "середина волны закрашена: {filled}");
        let top_row_empty = wave.rgba[..SIZE as usize * 4 * 20]
            .chunks_exact(4)
            .all(|c| c[3] == 0);
        assert!(top_row_empty, "волна не до самого края");
        let font = render(&r.join("engine-content/fonts/Inter-Regular.otf"))
            .unwrap()
            .unwrap();
        // У букв есть и сплошное тело, и мягкий край.
        let alphas: Vec<u8> = font.rgba.chunks_exact(4).map(|c| c[3]).collect();
        assert!(alphas.contains(&255));
        assert!(alphas.iter().any(|a| *a > 30 && *a < 220));
    }

    /// Миниатюры для просмотра глазами: `target/editor-preview/media-*.png`.
    #[test]
    #[ignore = "только для просмотра глазами"]
    fn media_preview() {
        let r = repo();
        let out = r.join("target/editor-preview");
        std::fs::create_dir_all(&out).unwrap();
        for f in [
            "ui/images/anvil.png",
            "assets/svg/illustration.svg",
            "apps/editor/testdata/ton.mp3",
            "engine-content/fonts/Inter-Regular.otf",
            "engine-content/fonts/NotoSansJP-ui.ttf",
            "engine-content/fonts/NotoSansSymbols2-Regular.ttf",
            "engine-content/fonts/NotoEmoji-Regular.ttf",
            "scenes/3d/models/crate.glb",
            "scenes/3d/models/machine.glb",
        ] {
            let p = render(&r.join(f)).unwrap().unwrap();
            let name = Path::new(f)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string();
            image::RgbaImage::from_raw(p.size, p.size, p.rgba)
                .unwrap()
                .save(out.join(format!("media-{name}.png")))
                .unwrap();
        }
    }
}
