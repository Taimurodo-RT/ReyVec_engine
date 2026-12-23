//! Портреты персонажей (Сю.17): картинки по настроениям в папке персонажа.
//!
//! Рядом с файлом персонажа `characters/kuznec.rchar` лежит папка `characters/kuznec/`,
//! в ней картинки: `obychno.png`, `zloy.png`, `rad.png`… Имя файла без расширения —
//! настроение. Реплика с настроением `zloy` показывает `zloy.png`; без настроения (или если
//! такой картинки нет) — «обычное» (`obychno`, `обычно`, `normal`), а нет и его — первую
//! картинку по алфавиту. Нет ни одной картинки — портрет рисуется инициалами.

use std::path::{Path, PathBuf};

/// Какие файлы считаются картинками портрета.
pub const EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// Имена «обычного» настроения: его показываем, когда настроение не задано.
pub const USUAL: [&str; 4] = ["obychno", "обычно", "normal", "default"];

/// Настроение и его картинка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mood {
    pub name: String,
    pub file: PathBuf,
}

/// Папка портретов персонажа `id` в папке сюжета `story`.
pub fn folder(story: &Path, id: &str) -> PathBuf {
    story.join("characters").join(id)
}

/// Картинки персонажа по алфавиту. Нет папки — пусто.
pub fn moods(story: &Path, id: &str) -> Vec<Mood> {
    let Ok(rd) = std::fs::read_dir(folder(story, id)) else {
        return Vec::new();
    };
    let mut out: Vec<Mood> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_picture(p))
        .filter_map(|p| {
            let name = p.file_stem()?.to_string_lossy().into_owned();
            // `zloy.glaza.png` — не настроение, а жизнь портрета `zloy` (Нв.7).
            if name.contains('.') {
                return None;
            }
            Some(Mood { name, file: p })
        })
        .collect();
    out.sort_by(|a, b| (a.name.to_lowercase(), &a.file).cmp(&(b.name.to_lowercase(), &b.file)));
    // Одно настроение двумя файлами (`rad.png` и `rad.jpg`) — берём первый.
    out.dedup_by(|b, a| a.name.eq_ignore_ascii_case(&b.name));
    out
}

/// Картинка ли это (по расширению).
pub fn is_picture(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Какую картинку показать для настроения `mood`.
pub fn pick<'a>(moods: &'a [Mood], mood: Option<&str>) -> Option<&'a Mood> {
    let same = |want: &str| {
        moods
            .iter()
            .find(|m| m.name.to_lowercase() == want.to_lowercase())
    };
    mood.and_then(same)
        .or_else(|| USUAL.iter().find_map(|u| same(u)))
        .or_else(|| moods.first())
}

/// Имя файла для настроения из перетащенной картинки: имя без расширения, без лишних
/// знаков; пустое — «obychno».
pub fn mood_of_file(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let clean: String = stem
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        USUAL[0].into()
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(name: &str) -> Mood {
        Mood {
            name: name.into(),
            file: PathBuf::from(format!("{name}.png")),
        }
    }

    #[test]
    fn mood_then_usual_then_first() {
        let list = [m("rad"), m("zloy"), m("obychno")];
        assert_eq!(pick(&list, Some("zloy")).unwrap().name, "zloy");
        assert_eq!(pick(&list, Some("ZLOY")).unwrap().name, "zloy");
        assert_eq!(pick(&list, Some("grustno")).unwrap().name, "obychno");
        assert_eq!(pick(&list, None).unwrap().name, "obychno");
        let list = [m("rad"), m("zloy")];
        assert_eq!(pick(&list, None).unwrap().name, "rad");
        assert!(pick(&[], Some("rad")).is_none());
    }

    #[test]
    fn pictures_are_found_in_the_character_folder() {
        let dir = std::env::temp_dir().join(format!("reyvec-portraits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = folder(&dir, "kuznec");
        std::fs::create_dir_all(&f).unwrap();
        for n in ["zloy.png", "Rad.JPG", "rad.webp", "zametka.txt"] {
            std::fs::write(f.join(n), b"").unwrap();
        }
        let names: Vec<String> = moods(&dir, "kuznec").into_iter().map(|m| m.name).collect();
        assert_eq!(names, ["Rad", "zloy"]);
        assert!(moods(&dir, "nikto").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dropped_file_names_become_moods() {
        assert_eq!(
            mood_of_file(Path::new("C:/x/Злой кузнец.png")),
            "Злой_кузнец"
        );
        assert_eq!(mood_of_file(Path::new("rad.png")), "rad");
        assert_eq!(mood_of_file(Path::new(".png")), "_png");
    }
}
