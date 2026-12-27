//! Пак Unity `.unitypackage`: архив tar.gz, где у каждого файла своя папка с именем-номером
//! (GUID), а в ней `asset` (сам файл), `asset.meta` (настройки импорта) и `pathname` (путь в
//! проекте). Модели переводятся в `.glb`, цвет и картинку материала дают файлы `.mat` пака.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::{Converted, Look, Looks, convert_bytes, ext_of, picture, stem_of};

/// Окончание файла пака.
pub const EXT: &str = "unitypackage";

/// Как идёт распаковка: смотрит и останавливает её другой поток.
#[derive(Debug, Default)]
pub struct Progress {
    /// Прочитано байт пака.
    pub read: AtomicU64,
    pub stop: AtomicBool,
}

/// Модель пака.
#[derive(Clone, Debug, PartialEq)]
pub struct PackModel {
    /// Путь в проекте Unity: `Assets/…/chair.fbx`.
    pub name: String,
    guid: String,
}

/// Распакованный пак: модели, материалы и картинки во временной папке. Папка удаляется
/// вместе с ним.
#[derive(Debug)]
pub struct Pack {
    dir: PathBuf,
    pub models: Vec<PackModel>,
    /// Модели, которые прочитать нечем (`.blend`, `.max`…).
    pub foreign: usize,
    /// GUID → путь в проекте Unity.
    names: HashMap<String, String>,
    /// GUID модели и номер материала в сетке → GUID материалов, которые ей дают готовые
    /// предметы (`.prefab`) пака, и сколько раз.
    worn: Worn,
}

type Worn = HashMap<(String, usize), HashMap<String, usize>>;

struct Counted<R> {
    inner: R,
    progress: Arc<Progress>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.progress.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("распаковка остановлена"));
        }
        let n = self.inner.read(buf)?;
        self.progress.read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

fn is_guid(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Drop for Pack {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

impl Pack {
    /// Распаковать пак в новую папку `dir` (её ещё не должно быть): остаётся только
    /// нужное моделям.
    pub fn open(path: &Path, dir: &Path, progress: &Arc<Progress>) -> Result<Self, String> {
        let fail = |e: std::io::Error| format!("пак «{}»: {e}", path.display());
        let file = std::fs::File::open(path).map_err(fail)?;
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).map_err(fail)?;
        }
        std::fs::create_dir(dir).map_err(fail)?;
        // С этого места папку при любой ошибке убирает Drop.
        let mut pack = Self {
            dir: dir.to_path_buf(),
            models: Vec::new(),
            foreign: 0,
            names: HashMap::new(),
            worn: Worn::new(),
        };
        let counted = Counted {
            inner: file,
            progress: progress.clone(),
        };
        let mut archive = tar::Archive::new(flate2::read::MultiGzDecoder::new(counted));
        for entry in archive.entries().map_err(fail)? {
            let mut entry = entry.map_err(fail)?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            // Имена на диске — только GUID и вид: путь из архива не выведет из папки.
            let inside = entry.path().map_err(fail)?.to_string_lossy().into_owned();
            let mut parts = inside.trim_start_matches("./").split('/');
            let (Some(guid), Some(kind), None) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            if !is_guid(guid) {
                continue;
            }
            let guid = guid.to_lowercase();
            match kind {
                "pathname" => {
                    let mut text = Vec::new();
                    entry.take(4096).read_to_end(&mut text).map_err(fail)?;
                    // Вторая строка бывает служебной.
                    let text = String::from_utf8_lossy(&text);
                    let name = text.lines().next().unwrap_or_default().trim().to_string();
                    pack.names.insert(guid, name);
                }
                "asset" | "asset.meta" => {
                    let to = pack.file(&guid, kind);
                    let mut out = std::fs::File::create(&to).map_err(fail)?;
                    std::io::copy(&mut entry, &mut out).map_err(fail)?;
                    drop(out);
                    // Путь пришёл раньше файла: лишнее не копим.
                    if pack.names.get(&guid).is_some_and(|n| !wanted(n)) {
                        std::fs::remove_file(&to).ok();
                    }
                }
                _ => {}
            }
            // Путь чаще идёт последним: тогда лишнее убирается здесь.
            if let Some(name) = pack.names.get(&guid_of(&inside))
                && !wanted(name)
            {
                for kind in ["asset", "asset.meta"] {
                    std::fs::remove_file(pack.file(&guid_of(&inside), kind)).ok();
                }
            }
        }
        for (guid, _) in pack.names.iter().filter(|(_, n)| ext_of(n) == "prefab") {
            read_prefab(&pack.text(guid, "asset"), &mut pack.worn);
            std::fs::remove_file(pack.file(guid, "asset")).ok();
        }
        for (guid, name) in &pack.names {
            match ext_of(name).as_str() {
                "fbx" | "obj" | "glb" if pack.file(guid, "asset").is_file() => {
                    pack.models.push(PackModel {
                        name: name.clone(),
                        guid: guid.clone(),
                    });
                }
                "blend" | "max" | "ma" | "mb" | "3ds" | "dae" | "c4d" => pack.foreign += 1,
                _ => {}
            }
        }
        pack.models
            .sort_by_cached_key(|m| (m.name.to_lowercase(), m.guid.clone()));
        if pack.names.is_empty() {
            return Err(format!("«{}»: это не пак Unity", path.display()));
        }
        Ok(pack)
    }

    fn file(&self, guid: &str, kind: &str) -> PathBuf {
        self.dir.join(format!("{guid}.{kind}"))
    }

    fn text(&self, guid: &str, kind: &str) -> String {
        std::fs::read(self.file(guid, kind))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    }

    /// Картинки пака: путь в проекте Unity и файл.
    pub(crate) fn pictures(&self) -> Vec<(&str, PathBuf)> {
        let mut out: Vec<_> = self
            .names
            .iter()
            .filter(|(_, n)| picture::EXTS.contains(&ext_of(n).as_str()))
            .map(|(guid, n)| (n.as_str(), self.file(guid, "asset")))
            .filter(|(_, f)| f.is_file())
            .collect();
        out.sort();
        out
    }

    /// Модель номер `index` — в `.glb`.
    pub fn convert(&self, index: usize) -> Result<Converted, String> {
        let m = self.models.get(index).ok_or("нет такой модели в паке")?;
        let data =
            std::fs::read(self.file(&m.guid, "asset")).map_err(|e| format!("«{}»: {e}", m.name))?;
        if ext_of(&m.name) == "glb" {
            return Ok(Converted {
                glb: data,
                notes: Vec::new(),
            });
        }
        let looks = PackLooks {
            pack: self,
            model: m,
            links: links(&self.text(&m.guid, "asset.meta")),
        };
        convert_bytes(&data, &looks).map_err(|e| format!("«{}»: {e}", m.name))
    }

    /// Материал, который предметы пака чаще всего дают этой модели.
    fn worn_by(&self, model: &str, slot: usize) -> Option<&str> {
        self.worn
            .get(&(model.to_string(), slot))?
            .iter()
            .filter(|(guid, _)| self.names.contains_key(*guid))
            .max_by_key(|(guid, n)| (**n, std::cmp::Reverse(*guid)))
            .map(|(guid, _)| guid.as_str())
    }

    /// Файл пака с таким именем (без окончания) и одним из окончаний; если их несколько —
    /// самый близкий по папкам к модели `near`.
    fn find(&self, stem: &str, exts: &[&str], near: &str) -> Option<&str> {
        let common = |name: &str| {
            name.split('/')
                .zip(near.split('/'))
                .take_while(|(a, b)| a == b)
                .count()
        };
        self.names
            .iter()
            .filter(|(_, n)| exts.contains(&ext_of(n).as_str()) && stem_of(n) == stem)
            .max_by_key(|(guid, n)| (common(n), std::cmp::Reverse(*guid)))
            .map(|(guid, _)| guid.as_str())
    }
}

/// Какие материалы предмет (`.prefab`, текст YAML) даёт моделям: у одного `m_GameObject`
/// ищутся сетка модели и список материалов.
fn read_prefab(text: &str, worn: &mut Worn) {
    let mut meshes: HashMap<&str, String> = HashMap::new();
    let mut lists: Vec<(&str, Vec<Option<String>>)> = Vec::new();
    for part in text.split("\n--- ") {
        let (mut object, mut mesh, mut list) = ("", None, None);
        for line in part.lines() {
            let line = line.trim();
            if line.starts_with("m_GameObject:") {
                object = field(line, "fileID").unwrap_or_default();
            } else if line.starts_with("m_Mesh:") {
                mesh = field(line, "guid");
            } else if line == "m_Materials:" {
                list = Some((Vec::new(), true));
            } else if let Some((list, true)) = &mut list
                && line.starts_with("- {fileID:")
            {
                list.push(field(line, "guid").map(str::to_lowercase));
            } else if let Some((_, open)) = &mut list {
                *open = false;
            }
        }
        if let Some(mesh) = mesh {
            meshes.insert(object, mesh.to_lowercase());
        }
        if let Some((list, _)) = list {
            lists.push((object, list));
        }
    }
    for (object, list) in lists {
        let Some(mesh) = meshes.get(object) else {
            continue;
        };
        for (slot, material) in list.into_iter().enumerate() {
            if let Some(m) = material {
                let seen = worn.entry((mesh.clone(), slot)).or_default();
                *seen.entry(m).or_insert(0) += 1;
            }
        }
    }
}

fn guid_of(inside: &str) -> String {
    inside
        .trim_start_matches("./")
        .split('/')
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

/// Нужен ли файл моделям.
fn wanted(name: &str) -> bool {
    let e = ext_of(name);
    matches!(e.as_str(), "fbx" | "obj" | "glb" | "mat" | "prefab")
        || picture::EXTS.contains(&e.as_str())
}

struct PackLooks<'a> {
    pack: &'a Pack,
    model: &'a PackModel,
    /// Имя материала модели → GUID файла `.mat` (выбрано в Unity руками).
    links: HashMap<String, String>,
}

impl Looks for PackLooks<'_> {
    fn look(&self, material: &str, slot: usize, files: &[String]) -> Look {
        let near = &self.model.name;
        let name = material.to_lowercase();
        let mat = self
            .links
            .get(material)
            .map(String::as_str)
            .filter(|g| self.pack.names.contains_key(*g))
            .or_else(|| self.pack.find(&name, &["mat"], near))
            .or_else(|| {
                // Unity умеет называть материал «модель-материал».
                let long = format!("{}-{name}", stem_of(near));
                self.pack.find(&long, &["mat"], near)
            })
            // Материал назначен не модели, а предмету из неё. У модели из нескольких
            // сеток это догадка: берётся тот, что встречается чаще.
            .or_else(|| self.pack.worn_by(&self.model.guid, slot))
            .map(|g| read_material(&self.pack.text(g, "asset")))
            .unwrap_or_default();
        let picture = |guid: &str| {
            std::fs::read(self.pack.file(guid, "asset"))
                .ok()
                .filter(|_| {
                    let name = self.pack.names.get(guid);
                    name.is_some_and(|n| picture::EXTS.contains(&ext_of(n).as_str()))
                })
        };
        let texture = mat.texture.as_deref().and_then(picture).or_else(|| {
            files
                .iter()
                .find_map(|f| self.pack.find(&stem_of(f), picture::EXTS, near))
                .and_then(picture)
        });
        Look {
            color: mat.color,
            texture,
        }
    }
}

/// Значение поля в строке вида `{fileID: 2800000, guid: 0a1b…, type: 3}`.
fn field<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let at = line.find(&format!("{name}: "))? + name.len() + 2;
    let rest = &line[at..];
    Some(rest[..rest.find([',', '}']).unwrap_or(rest.len())].trim())
}

/// Какие материалы назначены модели: раздел `externalObjects` её `.meta`.
fn links(meta: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let (mut material, mut name) = (false, None);
    for line in meta.lines() {
        let line = line.trim();
        if let Some(kind) = line.strip_prefix("type: ") {
            material = kind == "UnityEngine:Material";
        } else if let Some(n) = line.strip_prefix("name: ") {
            name = Some(n.trim_matches(['"', '\'']).to_string());
        } else if line.starts_with("second: {")
            && let (true, Some(n), Some(g)) = (material, name.take(), field(line, "guid"))
        {
            out.insert(n, g.to_lowercase());
        }
    }
    out
}

/// Цвет и картинка из файла `.mat` (текст YAML).
#[derive(Debug, Default, PartialEq)]
struct Mat {
    color: Option<[f32; 3]>,
    texture: Option<String>,
}

fn read_material(text: &str) -> Mat {
    /// Чем меньше, тем вернее это главная картинка; `None` — точно не она.
    fn rank(prop: &str) -> Option<usize> {
        let p = prop.to_lowercase();
        let known = ["_basemap", "_basecolormap", "_maintex"];
        if let Some(k) = known.iter().position(|n| *n == p) {
            return Some(k);
        }
        ["albedo", "diffuse", "basecolor", "base", "color", "main"]
            .iter()
            .position(|w| p.contains(w))
            .map(|k| known.len() + k)
    }
    let mut prop = "";
    let mut best: Option<(usize, String)> = None;
    let mut colors: HashMap<&str, [f32; 3]> = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        // Новые файлы: `- _MainTex:`, старые: `name: _MainTex`.
        let named = line
            .strip_prefix("- ")
            .and_then(|l| l.split_once(':'))
            .or_else(|| line.strip_prefix("name: ").map(|n| (n, "")));
        if let Some((n, value)) = named
            && n.starts_with('_')
        {
            prop = n;
            if let Some(c) = color(value) {
                colors.insert(n, c);
            }
        } else if let Some(value) = line.strip_prefix("second: ")
            && let Some(c) = color(value)
        {
            colors.insert(prop, c);
        } else if line.starts_with("m_Texture:")
            && let (Some(r), Some(g)) = (rank(prop), field(line, "guid"))
            && best.as_ref().is_none_or(|b| r < b.0)
        {
            best = Some((r, g.to_lowercase()));
        }
    }
    Mat {
        color: ["_BaseColor", "_Color"]
            .iter()
            .find_map(|n| colors.get(n).copied()),
        texture: best.map(|b| b.1),
    }
}

/// `{r: 1, g: 0.5, b: 0, a: 1}` — в линейный цвет (Unity хранит его как на экране).
fn color(value: &str) -> Option<[f32; 3]> {
    let get = |n: &str| field(value, n)?.parse::<f32>().ok();
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Some([linear(get("r")?), linear(get("g")?), linear(get("b")?)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_text_new_and_old() {
        let new = "Material:\n  m_SavedProperties:\n    m_TexEnvs:\n    - _BumpMap:\n        m_Texture: {fileID: 2800000, guid: AAAA, type: 3}\n    - _MainTex:\n        m_Texture: {fileID: 2800000, guid: BBBB, type: 3}\n    m_Colors:\n    - _Color: {r: 1, g: 0, b: 0, a: 1}\n    - _EmissionColor: {r: 0, g: 0, b: 0, a: 1}\n";
        let m = read_material(new);
        assert_eq!(m.texture.as_deref(), Some("bbbb"));
        assert_eq!(m.color, Some([1.0, 0.0, 0.0]));
        let old = "    m_TexEnvs:\n      data:\n        first:\n          name: _MainTex\n        second:\n          m_Texture: {fileID: 2800000, guid: cccc, type: 3}\n    m_Colors:\n      data:\n        first:\n          name: _Color\n        second: {r: 0, g: 1, b: 0, a: 1}\n";
        let m = read_material(old);
        assert_eq!(m.texture.as_deref(), Some("cccc"));
        assert_eq!(m.color, Some([0.0, 1.0, 0.0]));
        // Картинки нет: `{fileID: 0}`.
        assert_eq!(
            read_material("- _MainTex:\n m_Texture: {fileID: 0}\n"),
            Mat::default()
        );
    }

    #[test]
    fn prefab_dresses_the_model() {
        let text = "%YAML 1.1\n--- !u!23 &1\nMeshRenderer:\n  m_GameObject: {fileID: 7}\n  m_Materials:\n  - {fileID: 2100000, guid: AA, type: 2}\n  - {fileID: 0}\n  - {fileID: 2100000, guid: bb, type: 2}\n  m_Other:\n  - {fileID: 1, guid: cc, type: 2}\n--- !u!33 &2\nMeshFilter:\n  m_GameObject: {fileID: 7}\n  m_Mesh: {fileID: 4300000, guid: EE, type: 3}\n--- !u!23 &3\nMeshRenderer:\n  m_GameObject: {fileID: 8}\n  m_Materials:\n  - {fileID: 2100000, guid: dd, type: 2}\n";
        let mut worn = Worn::new();
        read_prefab(text, &mut worn);
        assert_eq!(worn.len(), 2);
        assert_eq!(worn[&("ee".into(), 0)]["aa"], 1);
        assert_eq!(worn[&("ee".into(), 2)]["bb"], 1);
    }

    #[test]
    fn meta_links_materials() {
        let meta = "ModelImporter:\n  externalObjects:\n  - first:\n      type: UnityEngine:Material\n      assembly: UnityEngine.CoreModule\n      name: Wood\n    second: {fileID: 2100000, guid: 0A0B, type: 2}\n  - first:\n      type: UnityEngine:Texture2D\n      name: tex\n    second: {fileID: 1, guid: ffff, type: 3}\n";
        let l = links(meta);
        assert_eq!(l.get("Wood").map(String::as_str), Some("0a0b"));
        assert_eq!(l.len(), 1);
    }
}
