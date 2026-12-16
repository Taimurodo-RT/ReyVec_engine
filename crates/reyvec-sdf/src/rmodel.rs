//! Готовая модель `.rmodel` (IsoClay С.3в): то, что кукер `reyvec-cook` собирает из файла
//! модели для игры. Внутри — программы деталей для реймарчинга (те же слова, что
//! собирает движок из дерева формы), сетка для режима «треугольники», материалы модели и
//! отпечаток исходника: по нему игра узнаёт, что готовая модель устарела.
//!
//! Файл двоичный, все числа — little-endian. Заголовок: `RVMODEL\0`, версия (`u32`),
//! отпечаток исходника (`u64`). Дальше разделы: метка из 4 букв, длина в байтах (`u32`),
//! содержимое, добивка нулями до 4 байт. Незнакомый раздел пропускается: в новых
//! версиях кукера разделов может стать больше.
//!
//! | Раздел | Что внутри |
//! | --- | --- |
//! | `MATS` | материалы модели текстом RON (`Vec<MaterialEntry>`) |
//! | `PART` | деталь: шар границ (4 × `f32`), коробка (6 × `f32`), число слов, слова программы |
//! | `MESH` | сетка: число вершин и номеров, места, нормали (3 × `f32`), материалы (`u32`), номера |
//! | `INFO` | отчёт кукера текстом (для человека) |

use glam::Vec3;

use crate::material_file::MaterialEntry;
use crate::shape_mesh::ShapeMesh;
use crate::shape3d::Program;

/// Окончание готовой модели.
pub const EXTENSION: &str = ".rmodel";
const MAGIC: &[u8; 8] = b"RVMODEL\0";
/// Версия формата, которую пишет и читает движок.
pub const VERSION: u32 = 1;

/// Деталь модели: программа реймарчинга и её границы (в координатах модели).
#[derive(Clone, Debug, PartialEq)]
pub struct CookedPart {
    pub words: Vec<u32>,
    pub bounds: Option<(Vec3, f32)>,
    pub bounds_box: Option<(Vec3, Vec3)>,
}

impl CookedPart {
    /// Деталь из собранной программы. Поля слоя и кирпичи поля (глина) в готовую модель
    /// пока не попадают — для них `None`.
    pub fn of(program: &Program) -> Option<Self> {
        (program.fields.is_empty() && program.bricks.is_empty()).then(|| Self {
            words: program.words.clone(),
            bounds: program.bounds,
            bounds_box: program.bounds_box,
        })
    }

    /// Программа для движка (рисование и расчёт на процессоре).
    pub fn program(&self) -> Program {
        Program {
            words: self.words.clone(),
            bounds: self.bounds,
            bounds_box: self.bounds_box,
            shadow_only: false,
            no_shadow: false,
            still: false,
            fields: Vec::new(),
            bricks: Vec::new(),
            bricked: false,
        }
    }
}

/// Готовая модель в памяти.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RModel {
    /// Отпечаток исходника (текст модели и всех моделей, на которые она ссылается).
    pub source_hash: u64,
    pub materials: Vec<MaterialEntry>,
    pub parts: Vec<CookedPart>,
    /// Сетка всей модели (режим «треугольники»); нет — модель бесконечна или пуста.
    pub mesh: Option<ShapeMesh>,
    /// Отчёт кукера для человека.
    pub info: String,
}

/// Отпечаток файлов исходника (FNV-1a, 64 бита): одинаковое содержимое — одинаковый
/// отпечаток на любой машине.
pub fn hash_sources<'a>(files: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for t in files {
        for &b in t.iter().chain([0u8].iter()) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_vec3(out: &mut Vec<u8>, v: Vec3) {
    v.to_array().iter().for_each(|&x| put_f32(out, x));
}

fn section(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(tag);
    put_u32(out, body.len() as u32);
    out.extend_from_slice(body);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

impl RModel {
    /// Байты файла `.rmodel`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        put_u32(&mut out, VERSION);
        out.extend_from_slice(&self.source_hash.to_le_bytes());
        let mats = ron::to_string(&self.materials).unwrap_or_default();
        section(&mut out, b"MATS", mats.as_bytes());
        for p in &self.parts {
            let mut b = Vec::new();
            let (c, r) = p.bounds.unwrap_or((Vec3::NAN, f32::NAN));
            put_vec3(&mut b, c);
            put_f32(&mut b, r);
            let (lo, hi) = p.bounds_box.unwrap_or((Vec3::NAN, Vec3::NAN));
            put_vec3(&mut b, lo);
            put_vec3(&mut b, hi);
            put_u32(&mut b, p.words.len() as u32);
            p.words.iter().for_each(|&w| put_u32(&mut b, w));
            section(&mut out, b"PART", &b);
        }
        if let Some(m) = &self.mesh {
            let mut b = Vec::new();
            put_u32(&mut b, m.positions.len() as u32);
            put_u32(&mut b, m.indices.len() as u32);
            put_f32(&mut b, m.cell);
            m.positions.iter().for_each(|&p| put_vec3(&mut b, p));
            m.normals.iter().for_each(|&n| put_vec3(&mut b, n));
            m.materials.iter().for_each(|&x| put_u32(&mut b, x));
            m.indices.iter().for_each(|&x| put_u32(&mut b, x));
            section(&mut out, b"MESH", &b);
        }
        section(&mut out, b"INFO", self.info.as_bytes());
        out
    }

    /// Читает файл `.rmodel`. Ошибка — словами: что не так и где.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(8)? != MAGIC {
            return Err("не готовая модель: нет подписи RVMODEL".into());
        }
        let version = r.u32()?;
        if version != VERSION {
            return Err(format!(
                "готовая модель версии {version}, а движок знает {VERSION}: соберите её заново"
            ));
        }
        let mut model = Self {
            source_hash: u64::from_le_bytes(r.take(8)?.try_into().unwrap_or_default()),
            ..Self::default()
        };
        while r.at < bytes.len() {
            let tag: [u8; 4] = r.take(4)?.try_into().unwrap_or_default();
            let len = r.u32()? as usize;
            let start = r.at;
            r.take(len)?;
            r.at = r.at.next_multiple_of(4).min(bytes.len());
            let body = &bytes[start..start + len];
            let mut s = Reader { bytes: body, at: 0 };
            match &tag {
                b"MATS" => {
                    let text = std::str::from_utf8(body).map_err(|e| format!("MATS: {e}"))?;
                    model.materials = ron::from_str(text).map_err(|e| format!("MATS: {e}"))?;
                }
                b"PART" => {
                    let c = s.vec3()?;
                    let radius = s.f32()?;
                    let lo = s.vec3()?;
                    let hi = s.vec3()?;
                    let n = s.u32()? as usize;
                    let words = (0..n).map(|_| s.u32()).collect::<Result<_, _>>()?;
                    model.parts.push(CookedPart {
                        words,
                        bounds: (!radius.is_nan()).then_some((c, radius)),
                        bounds_box: (!lo.is_nan()).then_some((lo, hi)),
                    });
                }
                b"MESH" => {
                    let nv = s.u32()? as usize;
                    let ni = s.u32()? as usize;
                    let cell = s.f32()?;
                    let positions = (0..nv).map(|_| s.vec3()).collect::<Result<_, _>>()?;
                    let normals = (0..nv).map(|_| s.vec3()).collect::<Result<_, _>>()?;
                    let materials = (0..nv).map(|_| s.u32()).collect::<Result<_, _>>()?;
                    let indices: Vec<u32> = (0..ni).map(|_| s.u32()).collect::<Result<_, _>>()?;
                    if indices.iter().any(|&i| i as usize >= nv) {
                        return Err("MESH: номер вершины за концом списка".into());
                    }
                    model.mesh = Some(ShapeMesh {
                        positions,
                        normals,
                        materials,
                        indices,
                        cell,
                    });
                }
                b"INFO" => model.info = String::from_utf8_lossy(body).into_owned(),
                _ => {}
            }
        }
        Ok(model)
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.bytes.len());
        let Some(end) = end else {
            return Err(format!("файл обрывается (байт {})", self.at));
        };
        let s = &self.bytes[self.at..end];
        self.at = end;
        Ok(s)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().unwrap_or_default(),
        ))
    }

    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn vec3(&mut self) -> Result<Vec3, String> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape3d::{Shape3, compile};

    fn sample() -> RModel {
        let shape = Shape3::Sphere { radius: 0.3 }.placed([0.0, 0.3, 0.0], [0.0; 3]);
        let program = compile(&shape).unwrap();
        let mesh = crate::shape_mesh::mesh_program(&program, &Default::default());
        RModel {
            source_hash: hash_sources(["модель".as_bytes()]),
            materials: vec![MaterialEntry {
                name: "глина".into(),
                ..ron::from_str(r##"(name: "x", color: "#c08060")"##).unwrap()
            }],
            parts: vec![CookedPart::of(&program).unwrap()],
            mesh,
            info: "отчёт".into(),
        }
    }

    #[test]
    fn bytes_round_trip() {
        let m = sample();
        assert!(m.mesh.as_ref().is_some_and(|s| s.triangle_count() > 50));
        let bytes = m.to_bytes();
        assert_eq!(bytes.len() % 4, 0);
        assert_eq!(RModel::from_bytes(&bytes).unwrap(), m);
        // Программа из файла считает то же расстояние.
        let p = m.parts[0].program();
        assert!((p.distance(Vec3::new(0.0, 0.3, 0.0)).0 + 0.3).abs() < 1e-5);
    }

    #[test]
    fn broken_files_say_why() {
        let bytes = sample().to_bytes();
        assert!(
            RModel::from_bytes(b"PNG")
                .unwrap_err()
                .contains("обрывается")
        );
        assert!(
            RModel::from_bytes(b"RVMODEX\0xxxxxxxxxxxx")
                .unwrap_err()
                .contains("подписи")
        );
        let mut v2 = bytes.clone();
        v2[8] = 2;
        assert!(RModel::from_bytes(&v2).unwrap_err().contains("версии 2"));
        assert!(RModel::from_bytes(&bytes[..bytes.len() - 9]).is_err());
        // Незнакомый раздел пропускается.
        let mut extra = bytes.clone();
        extra.extend_from_slice(b"NEW!");
        extra.extend_from_slice(&3u32.to_le_bytes());
        extra.extend_from_slice(&[1, 2, 3, 0]);
        assert_eq!(RModel::from_bytes(&extra).unwrap(), sample());
    }

    #[test]
    fn hash_changes_with_text() {
        let h = |parts: &[&str]| hash_sources(parts.iter().map(|p| p.as_bytes()));
        assert_eq!(h(&["а", "б"]), h(&["а", "б"]));
        assert_ne!(h(&["а", "б"]), h(&["аб"]));
        assert_ne!(h(&["а"]), h(&["б"]));
    }
}
