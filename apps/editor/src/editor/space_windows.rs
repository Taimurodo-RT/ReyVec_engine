//! Окна с интерьером на уровне 3D в тексте файла (ФИ.2г): список `interiors` сцены —
//! стекло, за которым комната из другого файла сцены (`docs/roadmap/interery.md`). Как и
//! остальные правки сцены (`space_edit`), меняется только нужное место текста.

use std::path::Path;

use reyvec_space::interiors::{InteriorEntry, InteriorMethod, RoomEntry};

use super::ron_edit::{
    EditError, fields, insert_item, items, num, remove_item, set_item_field, skip_ws, value_end,
};
use super::shape_edit::{quoted, triple};

/// Комната нового окна, если в папке сцены своих комнат нет.
pub(crate) const NEW_ROOM: &str = "rooms/kvartira-gostinaya.rspace";

/// Способы окна: слово в файле и название.
pub(crate) const METHODS: [(InteriorMethod, &str, &str); 3] = [
    (InteriorMethod::Auto, "Auto", "сам по расстоянию"),
    (InteriorMethod::Views, "Views", "всегда объёмно"),
    (InteriorMethod::Box, "Box", "всегда коробкой"),
];

fn read<T: serde::de::DeserializeOwned>(t: &str) -> Option<T> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(t)
        .ok()
}

/// Текст поля `field` у самой сцены (`None` — поля нет).
fn root_value<'a>(text: &'a str, field: &str) -> Option<&'a str> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let f = fields(s, root)?.into_iter().find(|f| f.name == field)?;
    text.get(f.value.start..f.value.end)
}

/// Окна сцены по порядку (`None` — запись не читается).
pub(crate) fn windows(text: &str) -> Vec<Option<InteriorEntry>> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let Some(f) = fields(s, root).and_then(|f| f.into_iter().find(|f| f.name == "interiors"))
    else {
        return Vec::new();
    };
    let open = f.value.start;
    if s.get(open) != Some(&b'[') {
        return Vec::new();
    }
    items(s, open)
        .unwrap_or_default()
        .into_iter()
        .map(|it| read(&text[it..value_end(s, it)?]))
        .collect()
}

/// Коробка комнаты и проём из текста файла комнаты (`None` — это не комната).
pub(crate) fn room_of(text: &str) -> Option<RoomEntry> {
    read(root_value(text, "room")?)
}

/// Файлы комнат в папке сцены `dir` и глубже (до трёх уровней): сцены с полем `room`.
/// Пути — от `dir`, через `/`, по алфавиту.
pub(crate) fn rooms_in(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, depth: u32, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if path.is_dir() {
                if depth < 3 && !name.starts_with('.') {
                    walk(&path, &rel, depth + 1, out);
                }
            } else if name.ends_with(".rspace")
                && std::fs::read_to_string(&path).is_ok_and(|t| room_of(&t).is_some())
            {
                out.push(rel);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", 0, &mut out);
    out.sort();
    out
}

/// Комнаты и файлы, прочитанные недавно: окно сцены рисует рамку стекла каждый кадр,
/// а файл комнаты читается не чаще раза в две секунды.
struct Cache {
    rooms: Vec<(std::path::PathBuf, std::time::Instant, Option<RoomEntry>)>,
    lists: Vec<(std::path::PathBuf, std::time::Instant, Vec<String>)>,
}

thread_local! {
    static CACHE: std::cell::RefCell<Cache> = const {
        std::cell::RefCell::new(Cache { rooms: Vec::new(), lists: Vec::new() })
    };
}

const FRESH: std::time::Duration = std::time::Duration::from_secs(2);

/// Коробка комнаты из файла `room` (путь от папки сцены `dir`), с памятью на пару секунд.
pub(crate) fn room_cached(dir: &Path, room: &str) -> Option<RoomEntry> {
    let path = dir.join(room);
    CACHE.with_borrow_mut(|c| {
        if let Some((_, at, r)) = c.rooms.iter().find(|(p, ..)| *p == path)
            && at.elapsed() < FRESH
        {
            return *r;
        }
        let r = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| room_of(&t));
        c.rooms.retain(|(p, ..)| *p != path);
        c.rooms.push((path, std::time::Instant::now(), r));
        r
    })
}

/// [`rooms_in`] с памятью на пару секунд (список показывается каждый кадр).
pub(crate) fn rooms_cached(dir: &Path) -> Vec<String> {
    CACHE.with_borrow_mut(|c| {
        if let Some((_, at, list)) = c.lists.iter().find(|(p, ..)| p == dir)
            && at.elapsed() < FRESH
        {
            return list.clone();
        }
        let list = rooms_in(dir);
        c.lists.retain(|(p, ..)| p != dir);
        c.lists
            .push((dir.to_path_buf(), std::time::Instant::now(), list.clone()));
        list
    })
}

/// Новое окно серединой в `at`, стеклом к камере: `turn` — поворот, градусы. Ответ —
/// текст и номер окна.
pub(crate) fn add_window(
    text: &str,
    at: [f64; 3],
    turn: f64,
    room: &str,
) -> Result<(String, usize), EditError> {
    let n = windows(text).len();
    let item = format!(
        "(name: {}, room: {}, at: {}, turn: {})",
        quoted(&format!("окно {}", n + 1)),
        quoted(room),
        triple(at),
        num(turn)
    );
    Ok((insert_item(text, &[], "interiors", usize::MAX, &item)?, n))
}

/// Поле `field` окна `i` (значение уже текстом RON).
pub(crate) fn set_window(
    text: &str,
    i: usize,
    field: &str,
    value: &str,
) -> Result<String, EditError> {
    set_item_field(text, &[], "interiors", i, field, value)
}

pub(crate) fn move_window(text: &str, i: usize, at: [f64; 3]) -> Result<String, EditError> {
    set_window(text, i, "at", &triple(at))
}

pub(crate) fn remove_window(text: &str, i: usize) -> Result<String, EditError> {
    remove_item(text, &[], "interiors", i)
}

/// Поворот, чтобы стекло смотрело на точку `eye` (только вокруг вертикали; без поворота
/// стекло смотрит на +Z). Градусы, до десятых.
pub(crate) fn turn_towards(at: [f32; 3], eye: [f64; 3]) -> f64 {
    let dx = eye[0] - f64::from(at[0]);
    let dz = eye[2] - f64::from(at[2]);
    if dx == 0.0 && dz == 0.0 {
        return 0.0;
    }
    (dx.atan2(dz).to_degrees() * 10.0).round() / 10.0
}

#[cfg(test)]
pub(crate) fn method_word(m: InteriorMethod) -> &'static str {
    METHODS.iter().find(|x| x.0 == m).map_or("Auto", |x| x.1)
}

pub(crate) fn method_label(m: InteriorMethod) -> &'static str {
    METHODS.iter().find(|x| x.0 == m).map_or("?", |x| x.2)
}

/// Подпись окна в списках: имя или «Окно 2 — kvartira-spalnya».
pub(crate) fn window_label(i: usize, w: Option<&InteriorEntry>) -> String {
    match w {
        Some(w) if !w.name.is_empty() => w.name.clone(),
        Some(w) => {
            let room = w.room.rsplit('/').next().unwrap_or(&w.room);
            let room = room.strip_suffix(".rspace").unwrap_or(room);
            format!("Окно {} — {room}", i + 1)
        }
        None => format!("Окно {} (не читается)", i + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = "(\n    format: \"reyvec-space\",\n    version: 1,\n    materials: [(name: \"м\", color: \"#808080\")],\n    objects: [],\n)\n";

    fn scenes_3d() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d")
    }

    /// ФИ.2г: окно встаёт, двигается, меняет комнату, способ, свет; уровень после каждой
    /// правки читает движок, и окно находит свою комнату.
    #[test]
    fn windows_are_edited_in_place() {
        let (t, i) = add_window(SCENE, [1.0, 1.7, 0.0], 0.0, NEW_ROOM).unwrap();
        assert_eq!(i, 0);
        let (t, j) = add_window(&t, [4.0, 1.7, 0.0], 180.0, NEW_ROOM).unwrap();
        assert_eq!(j, 1);
        let t = move_window(&t, 1, [5.0, 2.0, 0.5]).unwrap();
        let t = set_window(&t, 1, "room", &quoted("rooms/magazin-knigi.rspace")).unwrap();
        let t = set_window(&t, 0, "method", method_word(InteriorMethod::Box)).unwrap();
        let t = set_window(&t, 0, "light", &num(0.1)).unwrap();
        let t = set_window(&t, 0, "mirror", "true").unwrap();
        let w = windows(&t);
        assert_eq!(w.len(), 2);
        let (a, b) = (w[0].as_ref().unwrap(), w[1].as_ref().unwrap());
        assert_eq!(a.method, InteriorMethod::Box);
        assert!(a.mirror && (a.light - 0.1).abs() < 1e-6);
        assert_eq!(b.at, [5.0, 2.0, 0.5]);
        assert_eq!(b.turn, 180.0);
        assert_eq!(window_label(0, Some(a)), "окно 1");
        let space = reyvec_space::SpaceScene::parse_in(&t, Some(&scenes_3d())).unwrap();
        assert_eq!(space.interiors.len(), 2);
        assert!(space.interiors.iter().all(|w| w.room.is_ok()));
        let t = remove_window(&t, 0).unwrap();
        assert_eq!(windows(&t).len(), 1);
        reyvec_space::SpaceScene::parse_in(&t, Some(&scenes_3d())).unwrap();
    }

    /// Комнаты в папке сцен находятся по полю `room`, а обычные сцены — нет.
    #[test]
    fn rooms_are_found_by_their_field() {
        let rooms = rooms_in(&scenes_3d());
        assert!(rooms.contains(&NEW_ROOM.to_owned()), "{rooms:?}");
        assert!(rooms.contains(&"rooms/magazin-knigi.rspace".to_owned()));
        assert!(!rooms.iter().any(|r| r == "interery.rspace"));
        let text = std::fs::read_to_string(scenes_3d().join(NEW_ROOM)).unwrap();
        assert_eq!(room_of(&text).unwrap().size, [3.0, 3.0, 4.0]);
    }

    /// Стекло к камере: камера на +X — поворот 90°.
    #[test]
    fn glass_turns_to_the_camera() {
        assert_eq!(turn_towards([0.0; 3], [5.0, 1.0, 0.0]), 90.0);
        assert_eq!(turn_towards([0.0; 3], [0.0, 1.0, 5.0]), 0.0);
    }
}
