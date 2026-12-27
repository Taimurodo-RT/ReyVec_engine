//! Пятна на предметах (Мт.8): кровь, грязь, сажа и вода на сплошных материалах.
//!
//! Пятно привязано к детали предмета, на которую легло, и лежит в её осях, поэтому едет и
//! крутится вместе с предметом. Своей таблицы в буфере сцены у пятен нет: деталь с пятнами
//! получает собственную копию материала ([`Shape3::Paint`] вокруг детали), а пятна лежат в
//! записи сплошного материала этой копии ([`crate::solid_material::solid_words`]).
//! Освещение уже знает деталь в точке (Мт.2) и считает пятна в её осях.

use glam::Vec3;

use crate::shape3d::{Material3, Shape3, compile, part_frame};
use crate::solid_material::{MAX_STAINS, SolidFace, Stain3, StainEntry, StainKind};

/// Сколько деталей перебирается, чтобы найти ту, на которую легло пятно.
const MAX_LEAVES: usize = 256;

/// Форма предмета `shape` (материал всего предмета — `material`) с пятнами `stains`: каждая
/// деталь, на которую легло пятно, получает копию своего материала с пятнами (копии
/// добавляются в конец `materials`). Ошибка — понятным текстом: пятно не на сплошном
/// материале, деталь не нашлась, на одной детали больше [`MAX_STAINS`] пятен.
pub fn place_stains(
    shape: &Shape3,
    material: u32,
    materials: &mut Vec<Material3>,
    stains: &[StainEntry],
) -> Result<Shape3, String> {
    place_stains_with(shape, material, materials, stains, &|_| false).map(|(s, _)| s)
}

/// То же для пятен на ходу (выстрел из скрипта): `own(m)` — материал `m` уже копия одной
/// детали этого предмета (её сделали прошлые пятна), его можно менять на месте, без новой
/// копии. На полной копии самое старое пятно уходит, а не ошибка. Ответ — форма и номера
/// копий, в которые легли пятна.
pub fn place_stains_with(
    shape: &Shape3,
    material: u32,
    materials: &mut Vec<Material3>,
    stains: &[StainEntry],
    own: &dyn Fn(u32) -> bool,
) -> Result<(Shape3, Vec<u32>), String> {
    if stains.is_empty() {
        return Ok((shape.clone(), Vec::new()));
    }
    let mut touched: Vec<u32> = Vec::new();
    let program =
        |s: &Shape3| compile(&s.at_time(0.0).paint(material)).map_err(|e| format!("пятна: {e}"));
    let whole = program(shape)?;
    let leaves = leaf_count(shape);
    // Деталь (номер в обходе) → номер копии материала.
    let mut copies: Vec<(usize, u32)> = Vec::new();
    for (n, st) in stains.iter().enumerate() {
        let label = format!("пятно {}", n + 1);
        if !(st.size.is_finite() && st.size > 0.0) {
            return Err(format!("{label}: size должен быть больше 0"));
        }
        let p = Vec3::from(st.at);
        let Some(hit) = whole.part_at(p) else {
            return Err(format!("{label}: в точке {:?} нет детали предмета", st.at));
        };
        let (_, m) = whole.distance(p);
        let Some(solid) = materials.get(m as usize).and_then(|m| m.solid) else {
            return Err(format!(
                "{label}: пятна бывают только на сплошных материалах (поле solid)"
            ));
        };
        // Какая деталь в обходе формы: красим по очереди пробным материалом.
        let probe = materials.len() as u32 + 1000;
        let leaf = (0..leaves.min(MAX_LEAVES))
            .find(|&j| {
                program(&paint_leaf(shape, j, probe)).is_ok_and(|w| w.distance(p).1 == probe)
            })
            .ok_or_else(|| format!("{label}: не нашлась деталь под пятном"))?;
        let copy = match copies.iter().find(|c| c.0 == leaf) {
            Some(c) => c.1,
            // Своя копия этой детали — та же запись, обёртка уже есть.
            None if own(m) => m,
            None => {
                // Копия берёт и пятна, что уже были у материала (дырки поверх пятен).
                materials.push(materials[m as usize]);
                let index = materials.len() as u32 - 1;
                copies.push((leaf, index));
                index
            }
        };
        let s = materials[copy as usize]
            .solid
            .as_mut()
            .expect("копия сплошная");
        if s.stain_count as usize >= MAX_STAINS {
            if !own(copy) {
                return Err(format!(
                    "{label}: на одной детали больше {MAX_STAINS} пятен не бывает"
                ));
            }
            // На ходу: самое старое пятно уходит.
            s.stains.rotate_left(1);
            s.stain_count -= 1;
        }
        let frame = part_frame(&whole.words, hit.index);
        let local = frame.point(p) - Vec3::from(solid.center);
        s.stains[s.stain_count as usize] = Stain3 {
            center: local.to_array(),
            radius: st.size * 0.5,
            kind: st.kind,
            amount: st.amount.clamp(0.0, 1.0),
            seed: st.seed,
        };
        s.stain_count += 1;
        if !touched.contains(&copy) {
            touched.push(copy);
        }
    }
    let mut out = shape.clone();
    for (leaf, copy) in copies {
        out = paint_leaf(&out, leaf, copy);
    }
    Ok((out, touched))
}

/// Дырка от пули в файле сцены (Мт.9): поле `holes` у предмета.
///
/// ```ron
/// holes: [(at: (0.1, 0.1, 0.0), size: 0.02)],
/// ```
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct HoleEntry {
    /// Точка на поверхности (м): сдвиг от места предмета, в его осях.
    pub at: [f32; 3],
    /// Поперечник дырки (м).
    pub size: f32,
    /// Дешёвая: только тёмный след, без выемки (для дальних и мелких попаданий).
    #[serde(default)]
    pub cheap: bool,
    /// Случайное число края подпалины.
    #[serde(default = "one")]
    pub seed: u32,
}

fn one() -> u32 {
    1
}

/// Форма предмета с дырками `holes` (Мт.9). Настоящая дырка — выемка: из формы вычитается
/// шар поперечником `size` с серединой в `at`, внутри виден сплошной материал детали, а
/// грань выемки у этой детали становится сломанной (`cut: Broken` копии её материала —
/// для всех срезов этой детали). Вокруг — подпалина (пятно сажи). Дешёвая дырка — только
/// тёмный след. Пятна дырок добавляются к пятнам детали ([`place_stains`]).
pub fn place_holes(
    shape: &Shape3,
    material: u32,
    materials: &mut Vec<Material3>,
    holes: &[HoleEntry],
) -> Result<Shape3, String> {
    place_holes_with(shape, material, materials, holes, &|_| false).map(|(s, _)| s)
}

/// То же на ходу, как [`place_stains_with`]: свои копии деталей меняются на месте.
pub fn place_holes_with(
    shape: &Shape3,
    material: u32,
    materials: &mut Vec<Material3>,
    holes: &[HoleEntry],
    own: &dyn Fn(u32) -> bool,
) -> Result<(Shape3, Vec<u32>), String> {
    if holes.is_empty() {
        return Ok((shape.clone(), Vec::new()));
    }
    for (n, h) in holes.iter().enumerate() {
        if !(h.size.is_finite() && h.size > 0.0) {
            return Err(format!("дырка {}: size должен быть больше 0", n + 1));
        }
    }
    let marks: Vec<StainEntry> = holes
        .iter()
        .map(|h| StainEntry {
            at: h.at,
            size: h.size * if h.cheap { 1.3 } else { 2.2 },
            kind: if h.cheap {
                StainKind::Soot
            } else {
                StainKind::Scorch
            },
            amount: if h.cheap { 1.0 } else { 0.85 },
            seed: h.seed,
        })
        .collect();
    let (marked, touched) = place_stains_with(shape, material, materials, &marks, own)
        .map_err(|e| e.replace("пятно", "дырка"))?;
    let real: Vec<Shape3> = holes
        .iter()
        .filter(|h| !h.cheap)
        .map(|h| {
            Shape3::Sphere {
                radius: h.size * 0.5,
            }
            .at(h.at)
        })
        .collect();
    if real.is_empty() {
        return Ok((marked, touched));
    }
    for &m in &touched {
        if let Some(s) = materials[m as usize].solid.as_mut() {
            s.cut = SolidFace::Broken;
        }
    }
    Ok((
        Shape3::Subtract {
            base: Box::new(marked),
            cut: real,
            smooth: 0.0,
        },
        touched,
    ))
}

/// Сколько деталей у формы в обходе [`paint_leaf`].
fn leaf_count(shape: &Shape3) -> usize {
    let mut n = 0;
    walk(shape, &mut |_| {
        n += 1;
        None
    });
    n
}

/// Форма, у которой деталь номер `target` (в обходе: части по порядку, основа раньше
/// вырезов) обёрнута в материал `material`. Деталь — примитив или то, что не делится
/// дальше (повтор, зеркало, стопка правок, модель).
pub fn paint_leaf(shape: &Shape3, target: usize, material: u32) -> Shape3 {
    let mut n = 0;
    walk(shape, &mut |leaf| {
        n += 1;
        (n - 1 == target).then(|| leaf.clone().paint(material))
    })
}

/// Обход деталей: `f` получает деталь и может её заменить.
fn walk(shape: &Shape3, f: &mut dyn FnMut(&Shape3) -> Option<Shape3>) -> Shape3 {
    let all = |shapes: &[Shape3], f: &mut dyn FnMut(&Shape3) -> Option<Shape3>| {
        shapes.iter().map(|s| walk(s, f)).collect::<Vec<_>>()
    };
    match shape {
        Shape3::Union { shapes, smooth } => Shape3::Union {
            shapes: all(shapes, f),
            smooth: *smooth,
        },
        Shape3::Intersect { shapes, smooth } => Shape3::Intersect {
            shapes: all(shapes, f),
            smooth: *smooth,
        },
        Shape3::Subtract { base, cut, smooth } => {
            let base = Box::new(walk(base, f));
            Shape3::Subtract {
                base,
                cut: all(cut, f),
                smooth: *smooth,
            }
        }
        Shape3::Move {
            at,
            turn,
            scale,
            shape,
        } => Shape3::Move {
            at: *at,
            turn: *turn,
            scale: *scale,
            shape: Box::new(walk(shape, f)),
        },
        Shape3::Paint { material, shape } => Shape3::Paint {
            material: *material,
            shape: Box::new(walk(shape, f)),
        },
        Shape3::Animate {
            bob,
            circle,
            spin,
            shape,
        } => Shape3::Animate {
            bob: *bob,
            circle: *circle,
            spin: *spin,
            shape: Box::new(walk(shape, f)),
        },
        leaf => f(leaf).unwrap_or_else(|| leaf.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid_material::{SolidEntry, StainKind, look_part, part_key};

    fn pine() -> Material3 {
        let e: SolidEntry = ron::from_str("(matter: \"pine\")").unwrap();
        Material3 {
            color: [0.5; 3],
            glow: 0.0,
            grid: false,
            texture: 0,
            shine: 0.0,
            rough: 0.0,
            bulb: false,
            solid: Some(e.resolve().unwrap()),
            maps: Default::default(),
        }
    }

    fn board() -> Shape3 {
        Shape3::Box {
            size: [0.9, 0.2, 0.3],
            round: 0.0,
        }
    }

    fn blood(at: [f32; 3]) -> StainEntry {
        StainEntry {
            at,
            size: 0.2,
            kind: StainKind::Blood,
            amount: 1.0,
            seed: 1,
        }
    }

    /// Пятно на второй доске: копия материала только у неё, пятно в её осях и едет с
    /// предметом.
    #[test]
    fn a_stain_sits_on_its_part_and_moves_with_it() {
        let shape = Shape3::Union {
            shapes: vec![board(), board().at([0.0, 0.5, 0.0])],
            smooth: 0.0,
        };
        let mut materials = vec![pine()];
        let stained = place_stains(&shape, 0, &mut materials, &[blood([0.1, 0.6, 0.0])]).unwrap();
        assert_eq!(materials.len(), 2, "одна копия");
        let s = materials[1].solid.unwrap();
        assert_eq!(s.stain_count, 1);
        let placed = |at: [f32; 3], turn: [f32; 3]| {
            compile(&stained.clone().placed(at, turn).paint(0)).unwrap()
        };
        // На месте пятна — копия, на первой доске — свой материал.
        let here = placed([0.0; 3], [0.0; 3]);
        assert_eq!(here.distance(Vec3::new(0.1, 0.6, 0.0)).1, 1);
        assert_eq!(here.distance(Vec3::new(0.1, 0.1, 0.0)).1, 0);
        // Предмет сдвинут и повёрнут: в середине пятна кровь, рядом на той же доске — нет.
        let moved = placed([2.0, 1.0, -1.0], [0.0, 90.0, 0.0]);
        let look_at = |prog: &crate::shape3d::Program, p: Vec3| {
            let hit = prog.part_at(p).unwrap();
            let frame = part_frame(&prog.words, hit.index);
            let m = prog.distance(p).1 as usize;
            look_part(
                &materials[m].solid.unwrap(),
                &frame,
                part_key(0, 0),
                hit.cut,
                p.to_array(),
                [0.0, 1.0, 0.0],
                0.0005,
            )
        };
        // Точка на верху второй доски над серединой пятна: в мире после поворота на 90°
        // вокруг Y локальный x уходит в −z.
        let center = Vec3::new(2.0, 1.6, -1.1);
        let away = Vec3::new(2.0, 1.6, -1.0 + 0.35);
        let red = |l: crate::solid_material::SolidLook| l.albedo[0] / l.albedo[1].max(1e-4);
        let (c, a) = (look_at(&moved, center), look_at(&moved, away));
        assert!(
            red(c) > 2.0 * red(a),
            "в середине пятна краснее: {c:?} {a:?}"
        );
    }

    #[test]
    fn stains_need_a_solid_material_and_a_part() {
        let mut plain = pine();
        plain.solid = None;
        let mut materials = vec![plain];
        let err = place_stains(&board(), 0, &mut materials, &[blood([0.0, 0.1, 0.0])]).unwrap_err();
        assert!(err.contains("сплошных"), "{err}");
        let mut materials = vec![pine()];
        let many: Vec<_> = (0..9).map(|i| blood([i as f32 * 0.05, 0.1, 0.0])).collect();
        let err = place_stains(&board(), 0, &mut materials, &many).unwrap_err();
        assert!(err.contains("больше 8"), "{err}");
    }

    /// Дырка в доске: выемка, внутри грань сломана, вокруг подпалина; дешёвая — без выемки.
    #[test]
    fn a_bullet_hole_is_a_real_dent_with_a_broken_face() {
        let mut materials = vec![pine()];
        let hole = |cheap| HoleEntry {
            at: [0.1, 0.1, 0.0],
            size: 0.04,
            cheap,
            seed: 1,
        };
        let out = place_holes(&board(), 0, &mut materials, &[hole(false)]).unwrap();
        let prog = compile(&out.clone().paint(0)).unwrap();
        // Дно выемки на 2 см ниже верха доски, и это срез сломанной копии материала.
        let bottom = Vec3::new(0.1, 0.08, 0.0);
        assert!(prog.distance(bottom).0.abs() < 1e-4);
        let hit = prog.part_at(bottom).unwrap();
        assert!(hit.cut);
        let m = prog.distance(bottom).1 as usize;
        let s = materials[m].solid.unwrap();
        assert_eq!((m, s.cut, s.stain_count), (1, SolidFace::Broken, 1));
        assert_eq!(s.stains[0].kind, StainKind::Scorch);
        // Внутри выемки подпалины нет, на кольце вокруг — есть.
        let local = |p: Vec3| {
            let f = part_frame(&prog.words, hit.index);
            (f.point(p) - Vec3::from(s.center)).to_array()
        };
        let mix = crate::solid_material::stain_mix;
        assert_eq!(mix(&s, local(bottom)).burn, 0.0);
        assert!(mix(&s, local(Vec3::new(0.13, 0.1, 0.0))).burn > 0.2);
        // Дешёвая — поверхность цела, только след.
        let mut materials = vec![pine()];
        let cheap = place_holes(&board(), 0, &mut materials, &[hole(true)]).unwrap();
        let prog = compile(&cheap.paint(0)).unwrap();
        assert!(prog.distance(Vec3::new(0.1, 0.1, 0.0)).0.abs() < 1e-4);
        assert_eq!(materials[1].solid.unwrap().cut, SolidFace::Sawn);
    }

    /// Пятна на вырезанной доске ложатся на основу, а у составной формы — на свою деталь.
    #[test]
    fn leaves_are_counted_base_first() {
        let shape = Shape3::Subtract {
            base: Box::new(board()),
            cut: vec![Shape3::Sphere { radius: 0.1 }.at([0.3, 0.1, 0.0])],
            smooth: 0.0,
        };
        assert_eq!(leaf_count(&shape), 2);
        let mut materials = vec![pine()];
        let out = place_stains(&shape, 0, &mut materials, &[blood([0.3, 0.0, 0.0])]).unwrap();
        let Shape3::Subtract { base, .. } = out else {
            panic!("форма та же");
        };
        assert!(matches!(*base, Shape3::Paint { material: 1, .. }));
    }
}
