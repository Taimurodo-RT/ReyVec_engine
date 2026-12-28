//! Звук сцены 3D в тексте файла (Пд.1): акустика всей сцены (`acoustics`) и зоны
//! акустики (`sound_zones`) — коробки, внутри которых звуки игры звучат по-своему
//! (пещера в скале, зал в замке). Как и остальные правки сцены (`space_edit`), меняется
//! только нужное место текста.

use reyvec_scene::AcousticsDesc;
use reyvec_space::SoundZoneEntry;

use super::ron_edit::{
    EditError, fields, insert_item, items, remove_field, remove_item, set_item_field,
    set_root_field, skip_ws, value_end,
};
use super::shape_edit::triple;

/// Размер новой зоны, м: комната, в которой герой поместится с запасом.
pub(crate) const NEW_ZONE: [f64; 3] = [4.0, 3.0, 4.0];

/// Текст поля `field` у самой сцены (`None` — поля нет).
fn root_value<'a>(text: &'a str, field: &str) -> Option<&'a str> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let f = fields(s, root)?.into_iter().find(|f| f.name == field)?;
    text.get(f.value.start..f.value.end)
}

fn read<T: serde::de::DeserializeOwned>(t: &str) -> Option<T> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(t)
        .ok()
}

/// Акустика всей сцены (`None` — поля нет: открытое место).
pub(crate) fn acoustics(text: &str) -> Option<AcousticsDesc> {
    read(root_value(text, "acoustics")?)
}

/// Акустика всей сцены: `None` — поле убрать (открытое место).
pub(crate) fn set_acoustics(text: &str, a: Option<&AcousticsDesc>) -> Result<String, EditError> {
    match a {
        Some(a) => set_root_field(text, "acoustics", &a.text()),
        None => remove_field(text, &[], "acoustics"),
    }
}

/// Зоны акустики по порядку (`None` — запись не читается).
pub(crate) fn zones(text: &str) -> Vec<Option<SoundZoneEntry>> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let Some(f) = fields(s, root).and_then(|f| f.into_iter().find(|f| f.name == "sound_zones"))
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

/// Новая зона с серединой `at`: акустика «пещера» — так её сразу слышно. Ответ — текст
/// и номер зоны.
pub(crate) fn add_zone(text: &str, at: [f64; 3]) -> Result<(String, usize), EditError> {
    let n = zones(text).len();
    let item = format!(
        "(at: {}, size: {}, acoustics: \"cave\")",
        triple(at),
        triple(NEW_ZONE)
    );
    Ok((insert_item(text, &[], "sound_zones", usize::MAX, &item)?, n))
}

/// Поле `field` зоны `i` (значение уже текстом RON).
pub(crate) fn set_zone(
    text: &str,
    i: usize,
    field: &str,
    value: &str,
) -> Result<String, EditError> {
    set_item_field(text, &[], "sound_zones", i, field, value)
}

/// Середина зоны `i` в `at`.
pub(crate) fn move_zone(text: &str, i: usize, at: [f64; 3]) -> Result<String, EditError> {
    set_zone(text, i, "at", &triple(at))
}

/// Размеры зоны `i` (каждый не меньше 10 см).
pub(crate) fn resize_zone(text: &str, i: usize, size: [f64; 3]) -> Result<String, EditError> {
    set_zone(text, i, "size", &triple(size.map(|v| v.max(0.1))))
}

/// Акустика зоны `i`.
pub(crate) fn set_zone_acoustics(
    text: &str,
    i: usize,
    a: &AcousticsDesc,
) -> Result<String, EditError> {
    set_zone(text, i, "acoustics", &a.text())
}

pub(crate) fn remove_zone(text: &str, i: usize) -> Result<String, EditError> {
    remove_item(text, &[], "sound_zones", i)
}

/// Подпись зоны в списках: «Зона звука 2 — пещера».
pub(crate) fn zone_label(i: usize, z: Option<&SoundZoneEntry>) -> String {
    let place = z.map(|z| {
        let id = super::acoustics_ui::place_of(&z.acoustics);
        super::acoustics_ui::PLACES
            .iter()
            .find(|(p, _)| *p == id)
            .map_or(id.to_owned(), |(_, l)| (*l).to_owned())
    });
    match place {
        Some(p) => format!("Зона звука {} — {p}", i + 1),
        None => format!("Зона звука {} (не читается)", i + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = "(\n    format: \"reyvec-space\",\n    version: 1,\n    materials: [(name: \"м\", color: \"#808080\")],\n    objects: [],\n)\n";

    /// Пд.1: акустика сцены ставится и убирается, зоны добавляются, двигаются, меняют
    /// размер и акустику; файл после каждой правки читает движок, и зона слышна там, где
    /// её поставили.
    #[test]
    fn scene_acoustics_and_zones_are_edited_in_place() {
        assert!(acoustics(SCENE).is_none());
        let hall = crate::editor::acoustics_ui::with_place(None, "hall");
        let t = set_acoustics(SCENE, Some(&hall)).unwrap();
        assert_eq!(acoustics(&t), Some(hall.clone()));
        let (t, i) = add_zone(&t, [2.0, 1.5, 0.0]).unwrap();
        assert_eq!(i, 0);
        let (t, j) = add_zone(&t, [-5.0, 1.5, 0.0]).unwrap();
        assert_eq!(j, 1);
        let t = move_zone(&t, 1, [-6.0, 1.0, 1.0]).unwrap();
        let t = resize_zone(&t, 1, [2.0, 0.0, 2.0]).unwrap();
        let under = crate::editor::acoustics_ui::with_place(None, "underwater");
        let t = set_zone_acoustics(&t, 0, &under).unwrap();
        let z = zones(&t);
        assert_eq!(z.len(), 2);
        let second = z[1].as_ref().unwrap();
        assert_eq!(second.at, [-6.0, 1.0, 1.0]);
        assert_eq!(second.size, [2.0, 0.1, 2.0], "размер не меньше 10 см");
        let space = reyvec_space::SpaceScene::parse(&t).unwrap();
        assert_eq!(space.sound_zones.len(), 2);
        let base = space.acoustics;
        assert_eq!(
            reyvec_space::SoundZone3::pick(&space.sound_zones, [2.0, 1.5, 0.0], base),
            reyvec_scene::Acoustics::preset("underwater").unwrap()
        );
        assert_eq!(
            reyvec_space::SoundZone3::pick(&space.sound_zones, [20.0, 1.5, 0.0], base),
            reyvec_scene::Acoustics::preset("hall").unwrap(),
            "вне зон — акустика сцены"
        );
        let t = remove_zone(&t, 0).unwrap();
        assert_eq!(zones(&t).len(), 1);
        let t = set_acoustics(&t, None).unwrap();
        assert!(acoustics(&t).is_none());
        reyvec_space::SpaceScene::parse(&t).unwrap();
        assert!(zone_label(0, zones(&t)[0].as_ref()).ends_with("пещера"));
    }
}
