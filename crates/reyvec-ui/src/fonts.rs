//! Свои шрифты игры (ТК.1): файлы `.ttf`, `.otf`, `.ttc` в папке `ui/fonts` проекта.
//!
//! Шрифт зовут по имени файла без окончания (`ui/fonts/Pixel.ttf` — `.font(32, "Pixel")`)
//! или по имени семейства, записанному в самом файле. Встроенный шрифт — `Inter`. Буквы,
//! которых в своём шрифте нет (например, кириллица у пиксельного шрифта), берутся из
//! Inter, а за ним — из запасных шрифтов.
//!
//! Вид блока хранит не имя, а короткий номер ([`FontName`]): так наследуемые свойства
//! текста ([`crate::model::Ink`]) остаются простым значением. Файлы читаются один раз на
//! программу и потом берутся готовыми, пока файл не поменялся.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Номер имени шрифта, как оно написано в файле экрана.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontName(pub u32);

static NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Номер шрифта по имени; одно имя — всегда один номер.
pub fn intern(name: &str) -> FontName {
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = names.iter().position(|n| n == name) {
        return FontName(i as u32);
    }
    names.push(name.to_owned());
    FontName((names.len() - 1) as u32)
}

/// Имя шрифта по номеру.
pub fn name(id: FontName) -> String {
    let names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    names.get(id.0 as usize).cloned().unwrap_or_default()
}

/// Окончания файлов шрифтов.
pub const FONT_EXTENSIONS: &[&str] = &["ttf", "otf", "ttc"];

/// Шрифт из папки `ui/fonts`.
#[derive(Debug)]
pub struct ProjectFont {
    /// Имя файла без окончания: `Pixel`.
    pub name: String,
    /// Семейства из файла: их ищет раскладка текста.
    pub families: Vec<String>,
    pub data: Arc<Vec<u8>>,
}

/// Прочитанные файлы: путь, время правки, длина и шрифт.
type Cache = Vec<(PathBuf, Option<SystemTime>, u64, Arc<ProjectFont>)>;
static READ: Mutex<Cache> = Mutex::new(Vec::new());

/// Шрифты папки `ui/fonts` (без подпапок) по имени файла. Нечитаемые файлы пропущены.
pub fn read_dir(ui_dir: &Path) -> Vec<Arc<ProjectFont>> {
    let Ok(rd) = std::fs::read_dir(ui_dir.join("fonts")) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().is_some_and(|x| {
                    FONT_EXTENSIONS
                        .iter()
                        .any(|e| x.to_string_lossy().eq_ignore_ascii_case(e))
                })
        })
        .collect();
    files.sort();
    let mut cache = READ.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for p in files {
        let meta = std::fs::metadata(&p).ok();
        let stamp = meta.as_ref().and_then(|m| m.modified().ok());
        let len = meta.as_ref().map_or(0, std::fs::Metadata::len);
        if let Some((.., f)) = cache
            .iter()
            .find(|(q, s, l, _)| *q == p && *s == stamp && *l == len)
        {
            out.push(f.clone());
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else {
            continue;
        };
        let data = Arc::new(bytes);
        let Ok(families) = reyvec_text::TextLibrary::placeholder().add_font_shared(data.clone())
        else {
            continue;
        };
        let font = Arc::new(ProjectFont {
            name: p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            families,
            data,
        });
        cache.retain(|(q, ..)| *q != p);
        cache.push((p, stamp, len, font.clone()));
        out.push(font);
    }
    out
}

/// Семейство для раскладки по имени из файла экрана: `Inter`, имя файла из `ui/fonts`
/// (без учёта больших букв) или имя семейства из файла шрифта. `None` — такого нет.
pub fn family_of(fonts: &[Arc<ProjectFont>], wanted: &str) -> Option<String> {
    if wanted.eq_ignore_ascii_case(reyvec_text::DEFAULT_FAMILY) {
        return Some(reyvec_text::DEFAULT_FAMILY.to_owned());
    }
    fonts
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case(wanted))
        .and_then(|f| f.families.first().cloned())
        .or_else(|| {
            fonts
                .iter()
                .flat_map(|f| f.families.iter())
                .find(|n| n.eq_ignore_ascii_case(wanted))
                .cloned()
        })
}

/// Имена, которые можно писать в `.font(…, "имя")`: `Inter` и файлы `ui/fonts`.
pub fn names(fonts: &[Arc<ProjectFont>]) -> Vec<String> {
    std::iter::once(reyvec_text::DEFAULT_FAMILY.to_owned())
        .chain(fonts.iter().map(|f| f.name.clone()))
        .collect()
}
