//! Персонаж из листов кадров (Дм.1в): файл `*.rsprite` и выбор кадра по состоянию героя.
//!
//! На каждое движение — свой лист PNG, кадры в нём идут подряд слева направо (или
//! сеткой, если задано `columns`: строки сверху вниз). Файл персонажа говорит, какой лист
//! у какого движения, сколько в нём кадров и с какой скоростью их показывать:
//!
//! ```ron
//! (
//!     height: 1.9,          // высота кадра на сцене, единиц (ширина — по пропорции)
//!     feet: (0.5, 0.05),    // где в кадре ноги: доли от левого нижнего угла
//!     faces: Right,         // куда смотрит рисунок (Left — отразится сам)
//!     smooth: false,        // пиксельный рисунок — чёткие пиксели
//!     moves: {
//!         "стоит": (sheet: "stoit.png", frames: 4, fps: 6),
//!         "бежит": (sheet: "bezhit.png", frames: 8, fps: 12),
//!         "прыгает": (sheet: "pryzhok.png", frames: 3, fps: 10, looped: false),
//!     },
//! )
//! ```
//!
//! Обязательно только движение «стоит». Каких движений нет, те берутся у похожих
//! ([`fallback`]): нет «падает» — показывается «прыгает», нет его — «стоит».

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use reyvec_vector::Bitmap;
use serde::Deserialize;

/// Названия движений, которые герой умеет показывать, по порядку в подсказках.
pub const MOVES: [&str; 11] = [
    "стоит",
    "бежит",
    "прыгает",
    "падает",
    "рывок",
    "скользит по стене",
    "висит",
    "забирается",
    "бьёт",
    "урон",
    "повержен",
];

/// Чем заменить движение, которого нет в файле.
pub fn fallback(name: &str) -> Option<&'static str> {
    Some(match name {
        "падает" | "висит" | "забирается" | "рывок" => "прыгает",
        "скользит по стене" => "падает",
        "повержен" => "урон",
        "стоит" => return None,
        _ => "стоит",
    })
}

/// Самый большой лист по стороне, пикселей.
pub const MAX_SHEET: u32 = 8192;
/// Сколько кадров можно в одном движении.
pub const MAX_FRAMES: u32 = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Faces {
    #[default]
    Right,
    Left,
}

/// Файл персонажа как написан.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpriteFile {
    pub height: f64,
    #[serde(default = "feet_default")]
    pub feet: (f64, f64),
    #[serde(default)]
    pub faces: Faces,
    #[serde(default = "yes")]
    pub smooth: bool,
    pub moves: BTreeMap<String, MoveDesc>,
}

fn feet_default() -> (f64, f64) {
    (0.5, 0.0)
}

fn yes() -> bool {
    true
}

fn fps_default() -> f64 {
    10.0
}

/// Одно движение: лист, сколько кадров, кадров в секунду, по кругу или один раз.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveDesc {
    pub sheet: String,
    pub frames: u32,
    #[serde(default = "fps_default")]
    pub fps: f64,
    #[serde(default = "yes")]
    pub looped: bool,
    /// Кадров в строке листа; без него все кадры в одну строку.
    #[serde(default)]
    pub columns: Option<u32>,
}

/// Движение, готовое к показу: картинка листа и раскладка кадров.
#[derive(Debug)]
pub struct Move {
    pub name: String,
    pub sheet: Arc<Bitmap>,
    pub frames: u32,
    pub columns: u32,
    pub fps: f64,
    pub looped: bool,
}

impl Move {
    /// Номер кадра через `t` секунд от начала движения.
    pub fn frame_at(&self, t: f64) -> u32 {
        let n = (t.max(0.0) * self.fps).floor();
        let n = if n.is_finite() { n as u64 } else { 0 };
        if self.looped {
            (n % u64::from(self.frames)) as u32
        } else {
            n.min(u64::from(self.frames - 1)) as u32
        }
    }

    /// Движение один раз уже доиграло.
    pub fn done(&self, t: f64) -> bool {
        !self.looped && t * self.fps >= f64::from(self.frames)
    }

    /// Размер кадра в пикселях.
    pub fn frame_size(&self) -> [u32; 2] {
        let rows = self.frames.div_ceil(self.columns);
        [self.sheet.width / self.columns, self.sheet.height / rows]
    }

    /// Кусок листа под кадром `frame` в долях листа (левый, верхний, правый, нижний),
    /// с отступом в полпикселя внутрь: соседний кадр не просвечивает при сглаживании.
    pub fn uv(&self, frame: u32) -> [f32; 4] {
        let [fw, fh] = self.frame_size();
        let (col, row) = (frame % self.columns, frame / self.columns);
        let (w, h) = (self.sheet.width as f32, self.sheet.height as f32);
        let l = (col * fw) as f32 + 0.5;
        let t = (row * fh) as f32 + 0.5;
        let r = ((col + 1) * fw) as f32 - 0.5;
        let b = ((row + 1) * fh) as f32 - 0.5;
        [l / w, t / h, r / w, b / h]
    }
}

/// Персонаж, готовый к показу.
#[derive(Debug)]
pub struct SpriteSet {
    pub height: f64,
    pub feet: [f64; 2],
    pub faces: Faces,
    pub smooth: bool,
    /// По порядку имён; «стоит» есть всегда.
    pub moves: Vec<Move>,
}

impl SpriteSet {
    /// Номер движения `name`, а если его нет — похожего ([`fallback`]).
    pub fn find(&self, name: &str) -> usize {
        let mut name = name;
        loop {
            if let Some(i) = self.moves.iter().position(|m| m.name == name) {
                return i;
            }
            match fallback(name) {
                Some(next) => name = next,
                None => return 0,
            }
        }
    }

    /// Есть ли движение с таким именем в самом файле (без замены).
    pub fn has(&self, name: &str) -> bool {
        self.moves.iter().any(|m| m.name == name)
    }

    /// Читает файл персонажа `path` и все его листы (пути листов — от папки файла).
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("не прочитать {} ({e})", path.display()))?;
        let file = parse(&text)?;
        let dir = path.parent();
        Self::build(file, |sheet| {
            let p = reyvec_files::path_of(dir, sheet);
            let bytes =
                std::fs::read(&p).map_err(|e| format!("не прочитать {} ({e})", p.display()))?;
            decode_png(sheet, &bytes)
        })
    }

    /// Собирает персонажа из разобранного файла; `sheet` даёт картинку листа по пути.
    pub fn build(
        file: SpriteFile,
        mut sheet: impl FnMut(&str) -> Result<Bitmap, String>,
    ) -> Result<Self, String> {
        if !(file.height > 0.0 && file.height.is_finite()) {
            return Err(format!("height {}: нужна высота больше нуля", file.height));
        }
        if !file.moves.contains_key(MOVES[0]) {
            return Err(format!(
                "нет движения «{}» (оно нужно всегда); движения: {}",
                MOVES[0],
                MOVES.join(", ")
            ));
        }
        // Один лист у нескольких движений загружается один раз.
        let mut sheets: BTreeMap<String, Arc<Bitmap>> = BTreeMap::new();
        let mut moves = Vec::with_capacity(file.moves.len());
        for (name, m) in file.moves {
            if !MOVES.contains(&name.as_str()) {
                return Err(format!(
                    "движение «{name}» не знаю; бывают: {}",
                    MOVES.join(", ")
                ));
            }
            if m.frames == 0 || m.frames > MAX_FRAMES {
                return Err(format!(
                    "«{name}»: frames {} — нужно от 1 до {MAX_FRAMES}",
                    m.frames
                ));
            }
            if !(m.fps > 0.0 && m.fps.is_finite()) {
                return Err(format!("«{name}»: fps {} — нужно больше нуля", m.fps));
            }
            let columns = m.columns.unwrap_or(m.frames).clamp(1, m.frames);
            let bitmap = match sheets.get(&m.sheet) {
                Some(b) => b.clone(),
                None => {
                    let b = Arc::new(sheet(&m.sheet).map_err(|e| format!("«{name}»: {e}"))?);
                    sheets.insert(m.sheet.clone(), b.clone());
                    b
                }
            };
            let rows = m.frames.div_ceil(columns);
            if bitmap.width < columns || bitmap.height < rows {
                return Err(format!(
                    "«{name}»: лист {}×{} меньше, чем {columns}×{rows} кадров",
                    bitmap.width, bitmap.height
                ));
            }
            if bitmap.width % columns != 0 || bitmap.height % rows != 0 {
                tracing::warn!(
                    "Персонаж, «{name}»: лист {}×{} не делится ровно на {columns}×{rows} кадров, \
                     лишние пиксели справа и снизу не показываются",
                    bitmap.width,
                    bitmap.height
                );
            }
            moves.push(Move {
                name,
                sheet: bitmap,
                frames: m.frames,
                columns,
                fps: m.fps,
                looped: m.looped,
            });
        }
        // «стоит» — первым: на него падают все замены.
        moves.sort_by_key(|m| MOVES.iter().position(|n| *n == m.name));
        Ok(Self {
            height: file.height,
            feet: [file.feet.0, file.feet.1],
            faces: file.faces,
            smooth: file.smooth,
            moves,
        })
    }
}

/// Разбирает текст файла персонажа (необязательные поля пишутся без `Some(...)`).
pub fn parse(text: &str) -> Result<SpriteFile, String> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| e.to_string())
}

/// Читает PNG в RGBA8. Серые, палитровые и без прозрачности тоже подходят.
pub fn decode_png(name: &str, bytes: &[u8]) -> Result<Bitmap, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("«{name}» не PNG: {e}"))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| format!("«{name}»: картинка слишком большая"))?;
    let mut buf = vec![0; size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("«{name}»: {e}"))?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > MAX_SHEET || h > MAX_SHEET {
        return Err(format!(
            "«{name}»: размер {w}×{h}, а можно от 1 до {MAX_SHEET} по стороне"
        ));
    }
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
        png::ColorType::Indexed => return Err(format!("«{name}»: палитра не развернулась")),
    };
    if pixels.len() != (w * h * 4) as usize {
        return Err(format!("«{name}»: странный размер {w}×{h}"));
    }
    Ok(Bitmap::new(name, w, h, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(w: u32, h: u32) -> Bitmap {
        Bitmap::new("лист", w, h, vec![255; (w * h * 4) as usize])
    }

    fn file(text: &str) -> SpriteFile {
        parse(text).unwrap()
    }

    #[test]
    fn missing_moves_fall_back_to_similar_ones() {
        let set = SpriteSet::build(
            file(
                r#"(height: 2.0, moves: {
                    "стоит": (sheet: "a.png", frames: 4),
                    "прыгает": (sheet: "b.png", frames: 2, looped: false),
                })"#,
            ),
            |_| Ok(sheet(64, 16)),
        )
        .unwrap();
        assert_eq!(set.moves[set.find("стоит")].name, "стоит");
        assert_eq!(set.moves[set.find("падает")].name, "прыгает");
        assert_eq!(set.moves[set.find("скользит по стене")].name, "прыгает");
        assert_eq!(set.moves[set.find("бежит")].name, "стоит");
        assert_eq!(set.moves[set.find("повержен")].name, "стоит");
        assert!(!set.has("бежит"));
    }

    #[test]
    fn frames_loop_or_stop_on_the_last() {
        let set = SpriteSet::build(
            file(
                r#"(height: 2.0, moves: {
                    "стоит": (sheet: "a.png", frames: 4, fps: 10),
                    "бьёт": (sheet: "b.png", frames: 3, fps: 10, looped: false),
                })"#,
            ),
            |_| Ok(sheet(64, 16)),
        )
        .unwrap();
        let idle = &set.moves[set.find("стоит")];
        assert_eq!(idle.frame_at(0.0), 0);
        assert_eq!(idle.frame_at(0.15), 1);
        assert_eq!(idle.frame_at(0.45), 0);
        let hit = &set.moves[set.find("бьёт")];
        assert_eq!(hit.frame_at(0.25), 2);
        assert_eq!(hit.frame_at(5.0), 2);
        assert!(!hit.done(0.25));
        assert!(hit.done(0.31));
    }

    #[test]
    fn frame_pieces_are_cut_from_a_row_or_a_grid() {
        let set = SpriteSet::build(
            file(
                r#"(height: 2.0, moves: {
                    "стоит": (sheet: "a.png", frames: 4),
                    "бежит": (sheet: "b.png", frames: 6, columns: 3),
                })"#,
            ),
            |name| {
                Ok(if name == "a.png" {
                    sheet(40, 20)
                } else {
                    sheet(30, 20)
                })
            },
        )
        .unwrap();
        let idle = &set.moves[0];
        assert_eq!(idle.frame_size(), [10, 20]);
        assert_eq!(
            idle.uv(1),
            [10.5 / 40.0, 0.5 / 20.0, 19.5 / 40.0, 19.5 / 20.0]
        );
        let run = &set.moves[set.find("бежит")];
        assert_eq!(run.frame_size(), [10, 10]);
        // Пятый кадр (номер 4) — вторая строка, второй столбец.
        assert_eq!(
            run.uv(4),
            [10.5 / 30.0, 10.5 / 20.0, 19.5 / 30.0, 19.5 / 20.0]
        );
    }

    #[test]
    fn mistakes_are_named() {
        let err = |text: &str| SpriteSet::build(file(text), |_| Ok(sheet(8, 8))).unwrap_err();
        assert!(
            err(r#"(height: 2.0, moves: {"бежит": (sheet: "a.png", frames: 2)})"#)
                .contains("«стоит»")
        );
        assert!(err(r#"(height: 2.0, moves: {"стоит": (sheet: "a.png", frames: 2), "летит": (sheet: "a.png", frames: 1)})"#)
            .contains("«летит»"));
        assert!(
            err(r#"(height: 2.0, moves: {"стоит": (sheet: "a.png", frames: 0)})"#)
                .contains("frames 0")
        );
        assert!(
            err(r#"(height: 2.0, moves: {"стоит": (sheet: "a.png", frames: 20)})"#)
                .contains("меньше")
        );
    }

    #[test]
    fn one_sheet_for_two_moves_is_read_once() {
        let mut reads = 0;
        SpriteSet::build(
            file(
                r#"(height: 2.0, moves: {
                    "стоит": (sheet: "a.png", frames: 2),
                    "бежит": (sheet: "a.png", frames: 2),
                })"#,
            ),
            |_| {
                reads += 1;
                Ok(sheet(8, 4))
            },
        )
        .unwrap();
        assert_eq!(reads, 1);
    }

    #[test]
    fn png_of_any_colour_kind_becomes_rgba() {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 2, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        }
        let b = decode_png("x.png", &bytes).unwrap();
        assert_eq!((b.width, b.height), (2, 1));
        assert_eq!(b.rgba, vec![255, 0, 0, 255, 0, 0, 255, 255]);
        assert!(decode_png("y.png", b"not a png").is_err());
    }
}
