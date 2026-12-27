//! Пятна и дырки от пуль на предметах сцены 3D (Пд.3, движок — Мт.8 и Мт.9) прямо в
//! тексте: списки `stains` и `holes` у предмета. Точка пятна — сдвиг от места предмета в
//! его осях, поэтому редактор переводит точку щелчка из мира в оси предмета.

use glam::Vec3;
use reyvec_sdf::solid_material::{StainEntry, StainKind};
use reyvec_sdf::stains::HoleEntry;

use super::ron_edit::{
    EditError, fields, insert_item_at, items, num, remove_span, set_field_at, value_end,
};
use super::shape_edit::triple;
use super::space_edit;

/// Виды пятен и их названия.
pub(crate) const KINDS: [(StainKind, &str); 5] = [
    (StainKind::Blood, "кровь"),
    (StainKind::Dirt, "грязь"),
    (StainKind::Soot, "сажа"),
    (StainKind::Water, "вода"),
    (StainKind::Scorch, "подпалина"),
];

/// Слово вида в файле (`Blood`, `Dirt`…).
fn kind_word(k: StainKind) -> &'static str {
    match k {
        StainKind::Blood => "Blood",
        StainKind::Dirt => "Dirt",
        StainKind::Soot => "Soot",
        StainKind::Water => "Water",
        StainKind::Scorch => "Scorch",
    }
}

pub(crate) fn kind_label(k: StainKind) -> &'static str {
    KINDS.iter().find(|(x, _)| *x == k).map_or("?", |(_, l)| l)
}

/// Что ставится щелчком: пятно какого вида или дырка.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mark {
    Stain(StainKind),
    Hole,
}

impl Mark {
    fn field(self) -> &'static str {
        match self {
            Self::Stain(_) => "stains",
            Self::Hole => "holes",
        }
    }
}

/// Пятна предмета `o` по порядку (`None` — запись не читается).
pub(crate) fn stains(text: &str, o: usize) -> Vec<StainEntry> {
    space_edit::objects(text)
        .get(o)
        .cloned()
        .flatten()
        .map(|e| e.stains)
        .unwrap_or_default()
}

/// Дырки предмета `o` по порядку.
pub(crate) fn holes(text: &str, o: usize) -> Vec<HoleEntry> {
    space_edit::objects(text)
        .get(o)
        .cloned()
        .flatten()
        .map(|e| e.holes)
        .unwrap_or_default()
}

/// Точка мира `world` в осях предмета `o` (сдвиг от его места до поворота) — так её
/// пишет файл. `None` — предмета нет или он стоит на точке другого (там `at` — сдвиг от
/// точки, и пересчёт неочевиден: такой предмет правится в файле).
pub(crate) fn local_point(text: &str, o: usize, world: Vec3) -> Option<[f64; 3]> {
    let e = space_edit::objects(text).get(o).cloned().flatten()?;
    if e.on.is_some() {
        return None;
    }
    let rot = reyvec_sdf::shape3d::rotation(e.turn);
    let local = rot.transpose() * (world - Vec3::from(e.at));
    Some(space_edit::rounded(local))
}

/// Скобка `[` списка `field` предмета `o`; списка нет — он появляется пустым.
fn list_open(text: &str, o: usize, field: &str) -> Result<(String, usize), EditError> {
    let missing = || EditError(format!("нет предмета №{}", o + 1));
    let open = space_edit::object_open(text, o).ok_or_else(missing)?;
    let s = text.as_bytes();
    let f = fields(s, open).ok_or_else(|| EditError("не разобрать предмет".into()))?;
    match f.iter().find(|f| f.name == field) {
        Some(l) if s.get(l.value.start) == Some(&b'[') => Ok((text.to_owned(), l.value.start)),
        Some(_) => Err(EditError(format!("{field} должен быть списком [ ]"))),
        None => {
            let t = set_field_at(text, open, field, "[]")?;
            list_open(&t, o, field)
        }
    }
}

/// Новое пятно (или дырка) на предмете `o` в точке `at` (оси предмета), поперечник
/// `size` м. Ответ — текст и номер в своём списке.
pub(crate) fn add(
    text: &str,
    o: usize,
    mark: Mark,
    at: [f64; 3],
    size: f64,
) -> Result<(String, usize), EditError> {
    let n = match mark {
        Mark::Stain(_) => stains(text, o).len(),
        Mark::Hole => holes(text, o).len(),
    };
    // Разный край у соседних пятен: случайное число — номер.
    let seed = n as u32 + 1;
    let item = match mark {
        Mark::Stain(k) => format!(
            "(at: {}, size: {}, kind: {}, seed: {seed})",
            triple(at),
            num(size),
            kind_word(k)
        ),
        Mark::Hole => format!("(at: {}, size: {}, seed: {seed})", triple(at), num(size)),
    };
    let (t, open) = list_open(text, o, mark.field())?;
    Ok((insert_item_at(&t, open, usize::MAX, &item)?, n))
}

/// Поле `sub` элемента `i` списка (`stains` или `holes`) предмета `o`.
pub(crate) fn set(
    text: &str,
    o: usize,
    hole: bool,
    i: usize,
    sub: &str,
    value: &str,
) -> Result<String, EditError> {
    let field = if hole { "holes" } else { "stains" };
    let (t, open) = list_open(text, o, field)?;
    let s = t.as_bytes();
    let at = items(s, open)
        .and_then(|it| it.get(i).copied())
        .ok_or_else(|| EditError(format!("в списке {field} нет №{}", i + 1)))?;
    set_field_at(&t, at, sub, value)
}

/// Вид пятна `i` предмета `o`.
pub(crate) fn set_kind(text: &str, o: usize, i: usize, k: StainKind) -> Result<String, EditError> {
    set(text, o, false, i, "kind", kind_word(k))
}

/// Убрать пятно (`hole` — дырку) `i` у предмета `o`.
pub(crate) fn remove(text: &str, o: usize, hole: bool, i: usize) -> Result<String, EditError> {
    let field = if hole { "holes" } else { "stains" };
    let (t, open) = list_open(text, o, field)?;
    let s = t.as_bytes();
    let it = items(s, open).ok_or_else(|| EditError("не разобрать список".into()))?;
    let at = *it
        .get(i)
        .ok_or_else(|| EditError(format!("в списке {field} нет №{}", i + 1)))?;
    let end = value_end(s, at).ok_or_else(|| EditError("не разобрать элемент".into()))?;
    Ok(remove_span(&t, at, end))
}

/// Есть ли у предмета `o` сплошной материал (Matsynth): только на нём движок рисует
/// пятна. Ответ — имя материала без `solid`, если его нет.
pub(crate) fn needs_solid(text: &str, o: usize) -> Option<String> {
    let e = space_edit::objects(text).get(o).cloned().flatten()?;
    let solid = space_edit::materials(text)
        .into_iter()
        .flatten()
        .find(|m| m.name == e.material)
        .is_some_and(|m| m.solid.is_some());
    (!solid).then_some(e.material)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = "(\n    format: \"reyvec-space\",\n    version: 1,\n    materials: [\n        (name: \"доска\", color: \"#a07040\", solid: (matter: \"oak\")),\n        (name: \"серый\", color: \"#808080\"),\n    ],\n    objects: [\n        (name: \"ящик\", material: \"доска\", at: (1.0, 0.5, 0.0), turn: (0.0, 90.0, 0.0),\n            shape: Box(size: (1.0, 1.0, 1.0))),\n        (name: \"камень\", material: \"серый\", shape: Sphere(radius: 0.5)),\n    ],\n)\n";

    /// Пд.3: щелчок по боку повёрнутого ящика даёт точку в его осях; пятно и дырка
    /// встают, меняют вид и уходят; сцену после каждой правки читает движок (пятно легло
    /// на деталь — иначе разбор сцены дал бы ошибку).
    #[test]
    fn stains_and_holes_are_placed_where_clicked() {
        // Ящик повёрнут на 90° вокруг Y: его бок +X смотрит в мире вдоль −Z (или +Z).
        let world = Vec3::new(1.0, 0.5, 0.0)
            + reyvec_sdf::shape3d::rotation([0.0, 90.0, 0.0]) * Vec3::new(0.5, 0.1, 0.0);
        let at = local_point(SCENE, 0, world).unwrap();
        assert!(
            (at[0] - 0.5).abs() < 1e-3 && (at[1] - 0.1).abs() < 1e-3,
            "{at:?}"
        );
        let (t, i) = add(SCENE, 0, Mark::Stain(StainKind::Dirt), at, 0.2).unwrap();
        assert_eq!(i, 0);
        let (t, j) = add(&t, 0, Mark::Stain(StainKind::Blood), at, 0.1).unwrap();
        assert_eq!(j, 1);
        let (t, h) = add(&t, 0, Mark::Hole, [0.5, -0.2, 0.1], 0.03).unwrap();
        assert_eq!(h, 0);
        reyvec_space::SpaceScene::parse(&t).unwrap();
        let s = stains(&t, 0);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].kind, StainKind::Dirt);
        assert_ne!(s[0].seed, s[1].seed, "у соседних пятен разный край");
        let t = set_kind(&t, 0, 0, StainKind::Soot).unwrap();
        let t = set(&t, 0, false, 1, "size", "0.3").unwrap();
        let t = set(&t, 0, true, 0, "cheap", "true").unwrap();
        assert_eq!(stains(&t, 0)[0].kind, StainKind::Soot);
        assert_eq!(stains(&t, 0)[1].size, 0.3);
        assert!(holes(&t, 0)[0].cheap);
        reyvec_space::SpaceScene::parse(&t).unwrap();
        let t = remove(&t, 0, false, 0).unwrap();
        let t = remove(&t, 0, true, 0).unwrap();
        assert_eq!(stains(&t, 0).len(), 1);
        assert!(holes(&t, 0).is_empty());
        reyvec_space::SpaceScene::parse(&t).unwrap();
        assert_eq!(needs_solid(&t, 0), None);
        assert_eq!(needs_solid(&t, 1).as_deref(), Some("серый"));
    }
}
