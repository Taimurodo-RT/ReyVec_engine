//! Готовые кирпичи поля и тени-оболочки моделей на диске: при второй загрузке той же
//! модели в том же размере они читаются из файла, а не считаются заново (у модели в
//! сотни тысяч треугольников это секунды).
//!
//! Ключ — сами треугольники (их байты) и версия формата: поменялась модель, размер или
//! поворот — другой ключ, старый файл просто не берётся. Папку задаёт программа при
//! запуске ([`set_dir`]); без неё (тесты, проверки CI) кэша нет и всё считается.

use crate::brick3d::Brick;
use crate::shape3d::Shape3;
use glam::Vec3;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Версия формата файла: меняется, когда меняется печать кирпича или оболочек, — тогда
/// старые файлы кэша не подходят и считаются заново.
const VERSION: u32 = 1;
const MAGIC: &[u8; 8] = b"RVBAKE\0\0";

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Папка кэша на всё время работы программы (второй вызов ничего не меняет).
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// Кэш в папке по умолчанию ([`default_dir`]); лишнее сверх [`LIMIT`] стирается в
/// фоне, начиная с давно не записанных файлов.
pub fn use_default() {
    let Some(dir) = default_dir() else { return };
    if DIR.set(dir.clone()).is_ok() {
        std::thread::spawn(move || trim(&dir, LIMIT));
    }
}

/// Сколько байт кэша держать на диске.
pub const LIMIT: u64 = 4 << 30;

/// Стирает старые файлы кэша, пока вместе они больше `limit` байт.
fn trim(dir: &Path, limit: u64) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = read
        .filter_map(|e| {
            let e = e.ok()?;
            let m = e.metadata().ok()?;
            if !m.is_file() {
                return None;
            }
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    for (_, len, path) in files {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}

/// Папка кэша по умолчанию: `%LOCALAPPDATA%\ReyVec\cache\models` на Windows,
/// `$XDG_CACHE_HOME/reyvec/models` или `~/.cache/reyvec/models` на Linux.
pub fn default_dir() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return Some(
            PathBuf::from(local)
                .join("ReyVec")
                .join("cache")
                .join("models"),
        );
    }
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
        return Some(PathBuf::from(xdg).join("reyvec").join("models"));
    }
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".cache")
            .join("reyvec")
            .join("models")
    })
}

/// Что печётся по треугольникам модели: кирпич поля с числом незамкнутых кусков и
/// тени-оболочки с числом кусков без тени.
pub type Baked = ((Option<Brick>, usize), (Vec<Shape3>, usize));

/// Кирпич и оболочки по треугольникам: из кэша, если там есть, иначе `bake` и запись.
pub fn baked(triangles: &[[Vec3; 3]], bake: impl FnOnce() -> Baked) -> Baked {
    let Some(dir) = DIR.get() else {
        return bake();
    };
    let file = dir.join(format!("{}.bake", key(triangles)));
    if let Some(found) = std::fs::read(&file).ok().and_then(|b| decode(&b)) {
        return found;
    }
    let made = bake();
    write(dir, &file, &made);
    made
}

/// 128 бит от байтов треугольников (два хеша с разной «солью»).
fn key(triangles: &[[Vec3; 3]]) -> String {
    let half = |salt: u64| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        salt.hash(&mut h);
        VERSION.hash(&mut h);
        triangles.len().hash(&mut h);
        for t in triangles {
            for v in t {
                v.to_array().map(f32::to_bits).hash(&mut h);
            }
        }
        h.finish()
    };
    format!("{:016x}{:016x}", half(0x5265_7956), half(0x6563_2026))
}

fn write(dir: &Path, file: &Path, made: &Baked) {
    let Some(bytes) = encode(made) else { return };
    // Сначала во временный файл, потом переименование: оборванная запись не
    // оставит половину файла под настоящим именем.
    let tmp = file.with_extension(format!("tmp{}", std::process::id()));
    let ok = std::fs::create_dir_all(dir).is_ok()
        && std::fs::write(&tmp, bytes).is_ok()
        && std::fs::rename(&tmp, file).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn encode(((brick, open), (proxies, skipped)): &Baked) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(*open as u64).to_le_bytes());
    out.extend_from_slice(&(*skipped as u64).to_le_bytes());
    let shapes = ron::to_string(proxies).ok()?;
    out.extend_from_slice(&(shapes.len() as u64).to_le_bytes());
    out.extend_from_slice(shapes.as_bytes());
    match brick {
        None => out.push(0),
        Some(b) => {
            out.push(1);
            b.write_raw(&mut out);
        }
    }
    Some(out)
}

fn decode(bytes: &[u8]) -> Option<Baked> {
    let mut r = Reader(bytes);
    if r.take(8)? != MAGIC || r.u32()? != VERSION {
        return None;
    }
    let open = r.u64()? as usize;
    let skipped = r.u64()? as usize;
    let len = r.u64()? as usize;
    let proxies: Vec<Shape3> = ron::from_str(std::str::from_utf8(r.take(len)?).ok()?).ok()?;
    let brick = match r.take(1)?[0] {
        0 => None,
        1 => Some(Brick::read_raw(&mut r)?),
        _ => return None,
    };
    r.0.is_empty()
        .then_some(((brick, open), (proxies, skipped)))
}

/// Чтение по порядку из байтов файла кэша.
pub(crate) struct Reader<'a>(pub(crate) &'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    pub(crate) fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub(crate) fn f32(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.u32()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Vec<[Vec3; 3]> {
        let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) * 0.5;
        let c = [
            v(-1., -1., -1.),
            v(1., -1., -1.),
            v(1., 1., -1.),
            v(-1., 1., -1.),
            v(-1., -1., 1.),
            v(1., -1., 1.),
            v(1., 1., 1.),
            v(-1., 1., 1.),
        ];
        let q = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [1, 2, 6, 5],
            [0, 4, 7, 3],
        ];
        q.iter()
            .flat_map(|f| [[c[f[0]], c[f[1]], c[f[2]]], [c[f[0]], c[f[2]], c[f[3]]]])
            .collect()
    }

    /// Записанное и прочитанное — одно и то же: тот же кирпич до бита, те же оболочки.
    #[test]
    fn baked_survives_the_file() {
        let tris = cube();
        let made = (Brick::bake(&tris), crate::model3d::convex_proxies(&tris));
        let bytes = encode(&made).unwrap();
        let back = decode(&bytes).expect("читается");
        let (a, b) = (made.0.0.unwrap(), back.0.0.unwrap());
        assert_eq!(a.size(), b.size());
        assert_eq!(a.cell(), b.cell());
        assert_eq!(a.bounds_box(), b.bounds_box());
        assert_eq!(a.bytes(), b.bytes());
        assert_eq!(made.0.1, back.0.1);
        assert_eq!(made.1, back.1);
        // Обрезанный или чужой файл не берётся.
        assert!(decode(&bytes[..bytes.len() - 1]).is_none());
        assert!(decode(b"not a cache").is_none());
    }

    /// Сверх предела стираются самые старые файлы.
    #[test]
    fn trim_removes_oldest() {
        let dir = std::env::temp_dir().join(format!("reyvec-bake-trim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, name) in ["a", "b", "c"].iter().enumerate() {
            let f = dir.join(format!("{name}.bake"));
            std::fs::write(&f, [0u8; 100]).unwrap();
            let t =
                std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 + i as u64);
            std::fs::File::options()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
        trim(&dir, 150);
        let left: Vec<_> = ["a", "b", "c"]
            .iter()
            .filter(|n| dir.join(format!("{n}.bake")).exists())
            .collect();
        assert_eq!(left, [&"c"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Другие треугольники (сдвиг, размер) — другой ключ.
    #[test]
    fn key_follows_triangles() {
        let a = cube();
        let b: Vec<_> = a.iter().map(|t| t.map(|v| v * 2.0)).collect();
        assert_eq!(key(&a), key(&a.clone()));
        assert_ne!(key(&a), key(&b));
    }
}
