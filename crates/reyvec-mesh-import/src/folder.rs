//! Рабочая папка пака (С.9з): модели пака Unity лежат в ней готовыми `.glb`, их правят и
//! сохраняют на место, а сам пак не меняется. Папку целиком потом можно взять в игру.
//!
//! ```text
//! packs/<имя пака>/
//!     pack.json      что за пак, какие в нём модели и какие не перевелись
//!     modeli/…       модели .glb, папки как в паке
//!     kartinki/…     картинки пака: ими перекрашивают материалы
//! ```
//!
//! Перед первой записью модели рядом остаётся её исходный вид, `<имя>.glb.bak`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::{Pack, ext_of, picture, stem_of};

/// Описание папки; по нему её и узнают.
pub const FILE: &str = "pack.json";
pub const FORMAT: &str = "reyvec-pack";
pub const VERSION: u32 = 1;
const MODELS: &str = "modeli";
const PICTURES: &str = "kartinki";
/// Окончание исходного вида модели: `стол.glb` → `стол.glb.bak`.
pub const BACKUP: &str = "bak";

/// Сколько моделей переводить сразу: у каждой в памяти свои картинки.
const THREADS: usize = 4;

/// Как идёт перевод пака; смотрит и останавливает его другой поток.
#[derive(Debug, Default)]
pub struct Unfolding {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub stop: AtomicBool,
}

/// Имя файла, которое примет Windows.
pub fn safe_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let name = name.trim_matches(['.', ' ']);
    let stem = name.split('.').next().unwrap_or_default().to_lowercase();
    let port = |p: &str| {
        let n = stem.strip_prefix(p);
        n.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    };
    match name {
        "" => "модель".into(),
        n if ["con", "nul", "prn", "aux"].contains(&&*stem) || port("com") || port("lpt") => {
            format!("_{n}")
        }
        n => n.into(),
    }
}

/// Файл с исходным видом модели.
pub fn backup_of(model: &Path) -> PathBuf {
    let mut name = model.as_os_str().to_owned();
    name.push(".");
    name.push(BACKUP);
    name.into()
}

/// Карты нормалей, шероховатости и прочие нецветные: краской материалу они не служат.
fn is_colour(name: &str) -> bool {
    const OTHER: &[&str] = &[
        "n",
        "nrm",
        "norm",
        "normal",
        "normals",
        "normalmap",
        "nm",
        "bump",
        "height",
        "h",
        "disp",
        "displacement",
        "ao",
        "occlusion",
        "metal",
        "metallic",
        "metalness",
        "m",
        "r",
        "rough",
        "roughness",
        "smooth",
        "smoothness",
        "metallicsmoothness",
        "gloss",
        "spec",
        "specular",
        "mask",
        "maskmap",
        "orm",
        "rma",
        "arm",
    ];
    let stem = stem_of(name);
    let last = stem.rsplit(['_', '-', ' ', '.']).next().unwrap_or(&stem);
    // `Normal` в слитном имени: `WoodNormal`.
    !(stem.contains(['_', '-', ' ']) && OTHER.contains(&last) || stem.ends_with("normal"))
}

/// Раскладывает имена пака по папке: общее начало путей отбрасывается, повторы получают
/// номер.
struct Places {
    skip: usize,
    taken: HashSet<String>,
}

impl Places {
    fn new<'a>(names: impl Iterator<Item = &'a str> + Clone) -> Self {
        let folders = |n: &'a str| -> Vec<&'a str> {
            let mut parts: Vec<_> = n.split('/').collect();
            parts.pop();
            parts
        };
        let mut common: Option<Vec<&str>> = None;
        for n in names {
            let parts = folders(n);
            common = Some(match common {
                None => parts,
                Some(c) => {
                    let same = c.iter().zip(&parts).take_while(|(a, b)| a == b);
                    let n = same.count();
                    c[..n].to_vec()
                }
            });
        }
        Self {
            skip: common.map_or(0, |c| c.len()),
            taken: HashSet::new(),
        }
    }

    /// Место файла `name` с окончанием `ext`, папки через `/`.
    fn place(&mut self, name: &str, ext: &str) -> String {
        let mut parts: Vec<String> = name.split('/').skip(self.skip).map(safe_name).collect();
        let file = parts.pop().unwrap_or_default();
        let stem = file.rsplit_once('.').map_or(&*file, |f| f.0).to_string();
        for n in 1.. {
            let file = match n {
                1 => format!("{stem}.{ext}"),
                n => format!("{stem}-{n}.{ext}"),
            };
            let mut all = parts.clone();
            all.push(file);
            let path = all.join("/");
            if self.taken.insert(path.to_lowercase()) {
                return path;
            }
        }
        unreachable!("номера не кончаются")
    }
}

fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("«{}» не записать: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    std::fs::write(path, data).map_err(fail)
}

/// Перевести весь пак в рабочую папку `to` (её ещё не должно быть). Папка появляется
/// сразу готовой; оборвалось — не появляется.
pub fn unfold(pack: &Pack, source: &Path, to: &Path, seen: &Unfolding) -> Result<(), String> {
    if to.exists() {
        return Err(format!("папка «{}» уже есть", to.display()));
    }
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let draft = to.with_file_name(format!(".{name}.new"));
    // Осталась от оборванного запуска.
    std::fs::remove_dir_all(&draft).ok();
    let done = fill(pack, source, &name, &draft, seen).and_then(|()| {
        std::fs::rename(&draft, to).map_err(|e| format!("«{}» не записать: {e}", to.display()))
    });
    if done.is_err() {
        std::fs::remove_dir_all(&draft).ok();
    }
    done
}

fn fill(
    pack: &Pack,
    source: &Path,
    name: &str,
    dir: &Path,
    seen: &Unfolding,
) -> Result<(), String> {
    let mut places = Places::new(pack.models.iter().map(|m| &*m.name));
    let files: Vec<String> = pack
        .models
        .iter()
        .map(|m| places.place(&m.name, "glb"))
        .collect();
    seen.total.store(files.len(), Ordering::Relaxed);
    let next = AtomicUsize::new(0);
    // Что вышло с моделью: не перевелась — почему.
    let results: Mutex<Vec<Option<Result<(), String>>>> = Mutex::new(vec![None; files.len()]);
    // Не записалось (кончилось место) — дальше нет смысла.
    let fatal: Mutex<Option<String>> = Mutex::new(None);
    let work = || {
        loop {
            let k = next.fetch_add(1, Ordering::Relaxed);
            if k >= files.len() || seen.stop.load(Ordering::Relaxed) {
                return;
            }
            let made = pack.convert(k).and_then(|c| {
                let path = dir.join(MODELS).join(&files[k]);
                write(&path, &c.glb).inspect_err(|e| {
                    *fatal.lock().unwrap_or_else(PoisonError::into_inner) = Some(e.clone());
                    seen.stop.store(true, Ordering::Relaxed);
                })
            });
            results.lock().unwrap_or_else(PoisonError::into_inner)[k] = Some(made);
            seen.done.fetch_add(1, Ordering::Relaxed);
        }
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(THREADS));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(work);
        }
    });
    if let Some(e) = fatal.into_inner().unwrap_or_else(PoisonError::into_inner) {
        return Err(e);
    }
    if seen.stop.load(Ordering::Relaxed) {
        return Err("перевод пака остановлен".into());
    }
    let results = results.into_inner().unwrap_or_else(PoisonError::into_inner);
    let (mut models, mut skipped) = (Vec::new(), Vec::new());
    for ((m, file), r) in pack.models.iter().zip(&files).zip(results) {
        match r {
            Some(Ok(())) => models.push(json!({
                "file": format!("{MODELS}/{file}"), "unity": m.name,
            })),
            r => {
                let why = r.and_then(Result::err).unwrap_or_default();
                skipped.push(json!({ "unity": m.name, "why": why }));
            }
        }
    }
    if models.is_empty() {
        let why = skipped.first().and_then(|s| s["why"].as_str());
        let why = why.map_or_else(String::new, |w| format!(" ({w})"));
        return Err(format!("ни одна модель пака не перевелась{why}"));
    }
    let pictures = pack.pictures();
    let pictures: Vec<_> = pictures.iter().filter(|p| is_colour(p.0)).collect();
    let mut places = Places::new(pictures.iter().map(|p| p.0));
    for (name, file) in &pictures {
        if seen.stop.load(Ordering::Relaxed) {
            return Err("перевод пака остановлен".into());
        }
        let to = dir.join(PICTURES).join(places.place(name, &ext_of(name)));
        let fail = |e: std::io::Error| format!("«{}» не записать: {e}", to.display());
        std::fs::create_dir_all(to.parent().unwrap_or(dir)).map_err(fail)?;
        std::fs::copy(file, &to).map_err(fail)?;
    }
    let about = json!({
        "format": FORMAT,
        "version": VERSION,
        "name": name,
        "source": source.to_string_lossy(),
        "models": models,
        "skipped": skipped,
    });
    let text = serde_json::to_vec_pretty(&about).map_err(|e| e.to_string())?;
    write(&dir.join(FILE), &text)
}

/// Файл в рабочей папке.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    /// Путь внутри папки моделей или картинок, через `/`.
    pub name: String,
    /// Модель правили: рядом лежит её исходный вид.
    pub changed: bool,
}

/// Открытая рабочая папка.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub dir: PathBuf,
    pub name: String,
    pub models: Vec<Item>,
    pub pictures: Vec<Item>,
    /// Модели, которые не перевелись, и почему.
    pub skipped: Vec<(String, String)>,
}

fn items(root: &Path, exts: &[&str]) -> Vec<Item> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() {
                dirs.push(path);
            } else if exts.contains(&&*ext_of(&path.to_string_lossy())) {
                let name = path.strip_prefix(root).unwrap_or(&path);
                out.push(Item {
                    name: name.to_string_lossy().replace('\\', "/"),
                    changed: backup_of(&path).is_file(),
                    path,
                });
            }
        }
    }
    out.sort_by_cached_key(|i| i.name.to_lowercase());
    out
}

impl Folder {
    /// Открыть папку. Модели берутся с диска, а не из описания: добавленные руками видны.
    pub fn open(dir: &Path) -> Result<Self, String> {
        let file = dir.join(FILE);
        let fail = |e: &dyn std::fmt::Display| format!("«{}»: {e}", file.display());
        let text = std::fs::read(&file).map_err(|e| fail(&e))?;
        let about: Value = serde_json::from_slice(&text).map_err(|e| fail(&e))?;
        if about["format"] != FORMAT {
            return Err(fail(&"это не рабочая папка пака"));
        }
        if about["version"].as_u64().is_none_or(|v| v > VERSION.into()) {
            return Err(fail(&"папку записала более новая версия IsoClay"));
        }
        let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
        Ok(Self {
            dir: dir.to_path_buf(),
            name: word(&about["name"]),
            models: items(&dir.join(MODELS), &["glb"]),
            pictures: items(&dir.join(PICTURES), picture::EXTS),
            skipped: about["skipped"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| (word(&s["unity"]), word(&s["why"])))
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_windows_and_do_not_clash() {
        assert_eq!(safe_name("a:b?.fbx"), "a_b_.fbx");
        assert_eq!(safe_name(".."), "модель");
        assert_eq!(safe_name("CON.fbx"), "_CON.fbx");
        assert_eq!(safe_name("com1"), "_com1");
        assert_eq!(safe_name("комод"), "комод");
        let names = [
            "Assets/Farm/Models/Cow.fbx",
            "Assets/Farm/Models/cow.obj",
            "Assets/Farm/Old/../../Cow.fbx",
        ];
        let mut p = Places::new(names.iter().copied());
        assert_eq!(p.place(names[0], "glb"), "Models/Cow.glb");
        assert_eq!(p.place(names[1], "glb"), "Models/cow-2.glb");
        assert_eq!(p.place(names[2], "glb"), "Old/модель/модель/Cow.glb");
    }

    #[test]
    fn normal_maps_are_not_paint() {
        for n in [
            "Wood_N.png",
            "Wood_Normal.tga",
            "WoodNormal.png",
            "a_ao.png",
        ] {
            assert!(!is_colour(n), "{n}");
        }
        for n in [
            "Wood.png",
            "Farm_Texture_01_A.png",
            "Wood_Albedo.tga",
            "n.png",
        ] {
            assert!(is_colour(n), "{n}");
        }
    }
}
