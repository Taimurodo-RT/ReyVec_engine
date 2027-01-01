//! Генератор «дом» (Фб.5): коробка дома с этажами, проёмами под дверь и окна, цоколем,
//! карнизами между этажами, крышей трёх видов и крыльцом. Дверь, окна, фонарь и труба —
//! не часть дома: генератор отдаёт точки крепления (`Built::sockets`), и детали из
//! `models/детали` встают на них в сцене (`on: (object: ..., socket: ...)`), как на
//! домик из файла.
//!
//! Начало — середина низа, лицо смотрит на +Z, ширина вдоль X, глубина вдоль Z. Проёмы
//! — под детали из `models/детали`: дверь 1,0 × 2,1 м, окно 0,9 × 0,9 м.
//!
//! Точки: «дверь», «фонарь» (над дверью), «труба» (на крыше), окна — «окно <этаж>.<номер>»
//! слева направо, этажи с 1 (на первом этаже окна по бокам от двери).

use std::collections::BTreeMap;

use super::{Built, Generator, ParamKind, ParamSpec, Rng, Values};
use crate::material_file::{Color3, MaterialEntry};
use crate::shape_model::Socket;
use crate::shape3d::{SPLIT_MAX_PARTS, Shape3};

/// Генератор дома.
pub struct House;

/// Имя генератора в файлах рецептов.
pub const NAME: &str = "дом";

/// Проём двери (ширина, высота) — под `детали/дверь`.
const DOOR: [f32; 2] = [1.0, 2.1];
/// Проём окна — под `детали/окно`.
const WINDOW: f32 = 0.9;
/// Середина окна над полом этажа.
const WINDOW_Y: f32 = 1.6;
/// Толщина передней стены (в ней проёмы).
const FRONT: f32 = 0.4;
/// Свес крыши за стены.
const EAVE: f32 = 0.25;
/// Наименьший простенок между проёмами и до угла.
const PIER: f32 = 0.35;

const PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "ширина",
        hint: "Ширина фасада вдоль X",
        kind: ParamKind::Number {
            default: 6.0,
            min: 3.0,
            max: 14.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "глубина",
        hint: "Глубина дома вдоль Z",
        kind: ParamKind::Number {
            default: 4.5,
            min: 3.0,
            max: 10.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "этажи",
        hint: "Сколько этажей",
        kind: ParamKind::Number {
            default: 2.0,
            min: 1.0,
            max: 4.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "высота этажа",
        hint: "От пола до пола",
        kind: ParamKind::Number {
            default: 2.9,
            min: 2.6,
            max: 4.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "окна",
        hint: "Окон на этаже по фасаду (на первом этаже ещё и дверь)",
        kind: ParamKind::Number {
            default: 3.0,
            min: 0.0,
            max: 8.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "крыша",
        hint: "Двускатная — с фронтонами по бокам, вальмовая — четыре ската, плоская — плита",
        kind: ParamKind::Choice {
            options: &["двускатная", "вальмовая", "плоская"],
        },
    },
    ParamSpec {
        name: "наклон",
        hint: "Наклон скатов крыши",
        kind: ParamKind::Number {
            default: 32.0,
            min: 15.0,
            max: 50.0,
            unit: "°",
        },
    },
    ParamSpec {
        name: "крыльцо",
        hint: "Ступени и навес на столбах у двери",
        kind: ParamKind::Flag { default: true },
    },
    ParamSpec {
        name: "подъезды",
        hint: "Сколько дверей с крыльцом: фасад делится на столько секций, «окна» — у каждой",
        kind: ParamKind::Number {
            default: 1.0,
            min: 1.0,
            max: 4.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "боковые окна",
        hint: "Окна и на боковых стенах",
        kind: ParamKind::Flag { default: false },
    },
    ParamSpec {
        name: "пожарная лестница",
        hint: "Площадки и лестница на правой стене (у домов от двух этажей)",
        kind: ParamKind::Flag { default: false },
    },
    ParamSpec {
        name: "износ",
        hint: "0 — новый дом, 1 — старый: стены в пятнах, сколы штукатурки",
        kind: ParamKind::Number {
            default: 0.0,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "стены",
        hint: "Из чего стены",
        kind: ParamKind::Choice {
            options: &["штукатурка", "кирпич", "дерево", "камень"],
        },
    },
    ParamSpec {
        name: "кровля",
        hint: "Цвет крыши",
        kind: ParamKind::Choice {
            options: &["красная", "серая", "зелёная"],
        },
    },
];

/// Номера материалов дома.
const WALLS: u32 = 0;
const ROOF: u32 = 1;
const TRIM: u32 = 2;
const DIRTY: u32 = 3;
const IRON: u32 = 4;

fn material(name: &str, color: [f32; 3]) -> MaterialEntry {
    MaterialEntry {
        name: name.to_string(),
        color: Color3::Linear(color),
        glow: 0.0,
        grid: false,
        shine: 0.0,
        rough: 0.0,
        solid: None,
        relief: None,
    }
}

fn boxed(at: [f32; 3], size: [f32; 3], round: f32) -> Shape3 {
    moved(at, [0.0; 3], Shape3::Box { size, round })
}

fn moved(at: [f32; 3], turn: [f32; 3], shape: Shape3) -> Shape3 {
    Shape3::Move {
        at,
        turn,
        scale: 1.0,
        shape: Box::new(shape),
    }
}

fn paint(material: u32, shape: Shape3) -> Shape3 {
    Shape3::Paint {
        material,
        shape: Box::new(shape),
    }
}

/// Плоскость ската: внешняя нормаль `normal` (единичная), проходит через точку
/// `point`. Тело крыши — по эту сторону, где `normal·p < offset`.
fn plane_through(normal: [f32; 3], point: [f32; 3]) -> Shape3 {
    let offset = normal[0] * point[0] + normal[1] * point[1] + normal[2] * point[2];
    Shape3::Plane { normal, offset }
}

/// Середины `slots` проёмов этажа по X слева направо: фасад делится поровну.
fn openings(width: f32, slots: usize) -> Vec<f32> {
    (0..slots)
        .map(|i| -width / 2.0 + width * (i as f32 + 0.5) / slots as f32)
        .collect()
}

/// Материал куска стены: при износе часть кусков — грязные. Число случайности берётся
/// всегда, чтобы другие куски не менялись от износа.
fn dirty(rng: &mut Rng, wear: f32) -> u32 {
    if rng.chance(0.6 * wear) { DIRTY } else { WALLS }
}

/// Сколы штукатурки на передней стене этажа: неглубокие выемки у низа и по углам.
fn chips(
    rng: &mut Rng,
    wear: f32,
    width: f32,
    base: f32,
    floor_h: f32,
    front_z: f32,
) -> Vec<Shape3> {
    let mut cuts = Vec::new();
    for i in 0..4 {
        // Числа берутся всегда: при другом износе сколы те же, только их больше.
        let x = rng.range(-0.5, 0.5) * width;
        let corner = rng.chance(0.4);
        let w = rng.range(0.25, 0.6);
        let h = rng.range(0.15, 0.4);
        if (i as f32) >= (wear * 4.0).round() {
            continue;
        }
        let (x, y) = if corner {
            let side = if x < 0.0 { -1.0 } else { 1.0 };
            (side * width / 2.0, base + floor_h * rng.range(0.3, 0.8))
        } else {
            (x, base + h / 2.0 + 0.2)
        };
        cuts.push(boxed([x, y, front_z], [w, h, 0.12], 0.04));
    }
    cuts
}

/// Передняя стена этажа с вырезами `cuts` (проёмы, сколы) — полосами по X между
/// проёмами: у каждой полосы только её вырезы. Целая стена с вырезами всех проёмов —
/// одна деталь, и каждый шаг луча у фасада считал все вырезы этажа (дом на два подъезда:
/// замер 5080 — тени 0,95 → 2,38 мс). Полоса — стена, пересечённая с коробкой без
/// скруглений, поэтому вместе полосы дают ту же стену без швов, а сцена делит их на
/// детали-предметы со своими коробками.
fn wall_strips(wall: Shape3, cuts: Vec<Shape3>, front_z: f32) -> Vec<Shape3> {
    if cuts.is_empty() {
        return vec![wall];
    }
    let span = |c: &Shape3| {
        c.bounds_box()
            .map_or((f32::MIN, f32::MAX), |(lo, hi)| (lo.x, hi.x))
    };
    // Края полос — посередине между соседними вырезами (по их серединам).
    let mut mids: Vec<f32> = cuts
        .iter()
        .map(|c| {
            let (a, b) = span(c);
            (a + b) / 2.0
        })
        .collect();
    mids.sort_by(f32::total_cmp);
    mids.dedup_by(|a, b| (*a - *b).abs() < 0.3);
    let Some((lo, hi)) = wall.bounds_box() else {
        return vec![Shape3::Subtract {
            base: Box::new(wall),
            cut: cuts,
            smooth: 0.0,
        }];
    };
    let margin = 1.0;
    let mut edges = vec![lo.x - margin];
    edges.extend(mids.windows(2).map(|w| (w[0] + w[1]) / 2.0));
    edges.push(hi.x + margin);
    let (y, z) = ((lo.y + hi.y) / 2.0, front_z);
    let (h, d) = (hi.y - lo.y + 2.0 * margin, hi.z - lo.z + 2.0 * margin);
    edges
        .windows(2)
        .map(|e| {
            let (a, b) = (e[0], e[1]);
            let slab = boxed([(a + b) / 2.0, y, z], [b - a, h, d], 0.0);
            let piece = Shape3::Intersect {
                shapes: vec![wall.clone(), slab],
                smooth: 0.0,
            };
            let own: Vec<Shape3> = cuts
                .iter()
                .filter(|c| {
                    let (ca, cb) = span(c);
                    cb > a - 0.01 && ca < b + 0.01
                })
                .cloned()
                .collect();
            if own.is_empty() {
                piece
            } else {
                Shape3::Subtract {
                    base: Box::new(piece),
                    cut: own,
                    smooth: 0.0,
                }
            }
        })
        .collect()
}

/// Боковая стена этажа (`side` −1 — левая, 1 — правая) с окнами и точки окон.
fn side_wall(
    side: f32,
    width: f32,
    depth: f32,
    base: f32,
    floor_h: f32,
) -> (Shape3, Vec<[f32; 3]>) {
    let inner = depth - FRONT;
    let count = ((inner - PIER) / (WINDOW + PIER + 0.4)).floor().max(0.0) as usize;
    let x = side * (width / 2.0 - FRONT / 2.0);
    let wall = boxed(
        [x, base + floor_h / 2.0, -FRONT / 2.0 + 0.05],
        [FRONT, floor_h, inner + 0.1],
        0.03,
    );
    let mut cuts = Vec::new();
    let mut socks = Vec::new();
    for z in openings(inner, count) {
        let z = z - FRONT / 2.0;
        let y = base + WINDOW_Y;
        cuts.push(boxed(
            [side * width / 2.0, y, z],
            [0.22, WINDOW, WINDOW],
            0.03,
        ));
        socks.push([side * (width / 2.0 - 0.06), y, z]);
    }
    let shape = if cuts.is_empty() {
        wall
    } else {
        Shape3::Subtract {
            base: Box::new(wall),
            cut: cuts,
            smooth: 0.0,
        }
    };
    (shape, socks)
}

/// Пожарная лестница на правой стене у заднего угла.
fn fire_escape(width: f32, depth: f32, floors: usize, floor_h: f32) -> Vec<Shape3> {
    let x = width / 2.0 + 0.45;
    let z = -depth / 2.0 + 1.0;
    let mut parts = Vec::new();
    for floor in 1..floors {
        let y = floor as f32 * floor_h;
        // Площадка на кронштейнах и перила с трёх сторон.
        let mut bits = vec![
            boxed([x, y, z], [0.8, 0.05, 1.4], 0.01),
            boxed([x + 0.38, y + 0.5, z], [0.04, 0.04, 1.4], 0.0),
            boxed([x, y + 0.5, z - 0.68], [0.8, 0.04, 0.04], 0.0),
            boxed([x, y + 0.5, z + 0.68], [0.8, 0.04, 0.04], 0.0),
        ];
        for dz in [-0.68, 0.0, 0.68] {
            bits.push(boxed([x + 0.38, y + 0.25, z + dz], [0.04, 0.5, 0.04], 0.0));
        }
        parts.push(paint(
            IRON,
            Shape3::Union {
                shapes: bits,
                smooth: 0.0,
            },
        ));
    }
    // Лестница: две тетивы и перекладины через 30 см, от площадки второго этажа
    // до верха стен.
    let lo = floor_h;
    let hi = floors as f32 * floor_h + 0.6;
    let lz = z + 0.4;
    let mut bits = vec![
        boxed([x, (lo + hi) / 2.0, lz - 0.2], [0.04, hi - lo, 0.04], 0.0),
        boxed([x, (lo + hi) / 2.0, lz + 0.2], [0.04, hi - lo, 0.04], 0.0),
    ];
    let rungs = ((hi - lo) / 0.3).floor() as usize;
    for i in 1..rungs {
        bits.push(boxed([x, lo + i as f32 * 0.3, lz], [0.03, 0.03, 0.4], 0.0));
    }
    parts.push(paint(
        IRON,
        Shape3::Union {
            shapes: bits,
            smooth: 0.0,
        },
    ));
    parts
}

impl Generator for House {
    fn name(&self) -> &'static str {
        NAME
    }

    fn version(&self) -> u32 {
        1
    }

    fn params(&self) -> &'static [ParamSpec] {
        PARAMS
    }

    fn build(&self, _version: u32, seed: u64, v: &Values) -> Result<Built, String> {
        let width = v.number("ширина");
        let depth = v.number("глубина");
        let floors = v.number("этажи").round().max(1.0) as usize;
        let floor_h = v.number("высота этажа");
        let windows = v.number("окна").round().max(0.0) as usize;
        let roof = v.choice("крыша");
        let slope = v.number("наклон").to_radians();
        let porch = v.flag("крыльцо");
        let entrances = v.number("подъезды").round().max(1.0) as usize;
        let side_windows = v.flag("боковые окна");
        let ladder = v.flag("пожарная лестница") && floors > 1;
        let wear = v.number("износ");

        // Фасад делится на секции по подъезду. На первом этаже секции — дверь и окна,
        // проём занимает слот шириной не меньше проёма и простенка.
        let section = width / entrances as f32;
        let ground = windows + 1;
        let need = entrances as f32 * (ground as f32 * (DOOR[0] + PIER) + PIER);
        if need > width {
            let doors = if entrances == 1 {
                "дверь".to_string()
            } else {
                format!("{entrances} двери")
            };
            return Err(format!(
                "на первом этаже {doors} и по {windows} окон у каждой просят {need:.1} м \
                 фасада, а ширина {width} м: убавьте окна или подъезды или прибавьте ширину"
            ));
        }

        let mut rng = Rng::new(seed).split("дом");
        let mut wear_rng = Rng::new(seed).split("износ");
        let height = floors as f32 * floor_h;
        let front_z = depth / 2.0;
        let mut parts = Vec::new();
        let mut sockets = BTreeMap::new();
        let socket = |at: [f32; 3]| Socket { at, turn: [0.0; 3] };
        // Имя точки подъезда: у дома с одним подъездом — без номера.
        let numbered = |name: &str, k: usize| {
            if entrances == 1 {
                name.to_string()
            } else {
                format!("{name} {}", k + 1)
            }
        };

        // Дверь — в среднем слоте секции; если слотов чётное число, случай решает,
        // левее она или правее середины (у всех подъездов одинаково).
        let door_slot = if ground % 2 == 1 {
            ground / 2
        } else if rng.chance(0.5) {
            ground / 2 - 1
        } else {
            ground / 2
        };

        // Корпус. С боковыми окнами боковые стены — отдельные детали по этажам с
        // вырезами, а корпус уже на их толщину.
        let body_w = if side_windows {
            width - 2.0 * FRONT + 0.1
        } else {
            width
        };
        parts.push(paint(
            WALLS,
            boxed(
                [0.0, height / 2.0, -FRONT / 2.0 + 0.05],
                [body_w, height, depth - FRONT + 0.1],
                0.03,
            ),
        ));
        let mut doors_x = Vec::new();
        for floor in 0..floors {
            let base = floor as f32 * floor_h;
            let mut cuts = Vec::new();
            let mut number = 0;
            for k in 0..entrances {
                let left = -width / 2.0 + section * k as f32;
                let xs = openings(section, if floor == 0 { ground } else { windows });
                for (i, x) in xs.into_iter().enumerate() {
                    let x = x + left + section / 2.0;
                    if floor == 0 && i == door_slot {
                        doors_x.push(x);
                        cuts.push(boxed(
                            [x, DOOR[1] / 2.0, front_z],
                            [DOOR[0], DOOR[1], 0.26],
                            0.03,
                        ));
                        // Перемычка над дверью.
                        parts.push(paint(
                            TRIM,
                            boxed(
                                [x, DOOR[1] + 0.1, front_z + 0.02],
                                [DOOR[0] + 0.24, 0.12, 0.08],
                                0.02,
                            ),
                        ));
                        sockets.insert(numbered("дверь", k), socket([x, 0.0, front_z - 0.08]));
                        continue;
                    }
                    number += 1;
                    let y = base + WINDOW_Y;
                    cuts.push(boxed([x, y, front_z], [WINDOW, WINDOW, 0.22], 0.03));
                    // Подоконник.
                    parts.push(paint(
                        TRIM,
                        boxed(
                            [x, y - WINDOW / 2.0 - 0.03, front_z + 0.03],
                            [WINDOW + 0.2, 0.06, 0.14],
                            0.015,
                        ),
                    ));
                    sockets.insert(
                        format!("окно {}.{number}", floor + 1),
                        socket([x, y, front_z - 0.06]),
                    );
                }
            }
            cuts.extend(chips(&mut wear_rng, wear, width, base, floor_h, front_z));
            let wall = boxed(
                [0.0, base + floor_h / 2.0, front_z - FRONT / 2.0],
                [width, floor_h, FRONT],
                0.03,
            );
            let material = dirty(&mut wear_rng, wear);
            for strip in wall_strips(wall, cuts, front_z) {
                parts.push(paint(material, strip));
            }
            if side_windows {
                for (side, name) in [(-1.0, "лево"), (1.0, "право")] {
                    let (wall, socks) = side_wall(side, width, depth, base, floor_h);
                    parts.push(paint(dirty(&mut wear_rng, wear), wall));
                    for (n, at) in socks.into_iter().enumerate() {
                        sockets.insert(
                            format!("окно {name} {}.{}", floor + 1, n + 1),
                            Socket {
                                at,
                                turn: [0.0, side * 90.0, 0.0],
                            },
                        );
                        parts.push(paint(
                            TRIM,
                            boxed(
                                [
                                    side * (width / 2.0 + 0.03),
                                    at[1] - WINDOW / 2.0 - 0.03,
                                    at[2],
                                ],
                                [0.14, 0.06, WINDOW + 0.2],
                                0.015,
                            ),
                        ));
                    }
                }
            }
            // Карниз между этажами.
            if floor > 0 {
                parts.push(paint(
                    TRIM,
                    boxed([0.0, base, 0.0], [width + 0.08, 0.14, depth + 0.08], 0.02),
                ));
            }
        }
        for (k, &x) in doors_x.iter().enumerate() {
            sockets.insert(numbered("фонарь", k), socket([x, DOOR[1] + 0.35, front_z]));
        }

        // Цоколь, под дверями — разрывы.
        parts.push(paint(
            TRIM,
            Shape3::Subtract {
                base: Box::new(boxed(
                    [0.0, 0.1, 0.0],
                    [width + 0.1, 0.2, depth + 0.1],
                    0.02,
                )),
                cut: doors_x
                    .iter()
                    .map(|&x| boxed([x, 0.1, front_z], [DOOR[0], 0.5, 0.3], 0.0))
                    .collect(),
                smooth: 0.0,
            },
        ));

        // Крыльцо у каждой двери: две ступени, навес на двух столбах.
        if porch {
            for &door_x in &doors_x {
                let w = DOOR[0] + 0.9;
                parts.push(paint(
                    TRIM,
                    boxed([door_x, 0.08, front_z + 0.45], [w, 0.16, 0.9], 0.02),
                ));
                parts.push(paint(
                    TRIM,
                    boxed([door_x, 0.04, front_z + 1.05], [w, 0.08, 0.3], 0.02),
                ));
                let top = DOOR[1] + 0.6;
                for side in [-1.0, 1.0] {
                    parts.push(paint(
                        TRIM,
                        boxed(
                            [door_x + side * (w / 2.0 - 0.08), top / 2.0, front_z + 0.8],
                            [0.1, top, 0.1],
                            0.015,
                        ),
                    ));
                }
                parts.push(paint(
                    ROOF,
                    moved(
                        [door_x, top + 0.1, front_z + 0.5],
                        [12.0, 0.0, 0.0],
                        Shape3::Box {
                            size: [w + 0.3, 0.08, 1.2],
                            round: 0.02,
                        },
                    ),
                ));
            }
        }

        // Пожарная лестница — на правой стене у заднего угла: площадки на каждом этаже
        // со второго, перила, вертикальная лестница от площадки второго этажа до крыши.
        if ladder {
            parts.extend(fire_escape(width, depth, floors, floor_h));
        }
        // Крыша. Труба — на заднем скате, сбоку (сторону решает случай).
        let chimney_x = width * 0.28 * if rng.chance(0.5) { 1.0 } else { -1.0 };
        let chimney_z = -depth * 0.22;
        let (sin, cos) = slope.sin_cos();
        let tan = slope.tan();
        let half_d = depth / 2.0 + EAVE;
        match roof {
            "плоская" => {
                parts.push(paint(
                    ROOF,
                    boxed(
                        [0.0, height + 0.12, 0.0],
                        [width + 0.3, 0.24, depth + 0.3],
                        0.03,
                    ),
                ));
                // Невысокий бортик по краю.
                for (at, size) in [
                    ([0.0, height + 0.36, half_d], [width + 0.5, 0.24, 0.12]),
                    ([0.0, height + 0.36, -half_d], [width + 0.5, 0.24, 0.12]),
                    (
                        [width / 2.0 + EAVE, height + 0.36, 0.0],
                        [0.12, 0.24, depth + 0.5],
                    ),
                    (
                        [-width / 2.0 - EAVE, height + 0.36, 0.0],
                        [0.12, 0.24, depth + 0.5],
                    ),
                ] {
                    parts.push(paint(TRIM, boxed(at, size, 0.02)));
                }
                sockets.insert(
                    "труба".to_string(),
                    socket([chimney_x, height + 0.24, chimney_z]),
                );
            }
            "вальмовая" => {
                // Четыре ската сходятся: тело — коробка, срезанная четырьмя плоскостями
                // через линии свеса. Низ коробки ниже свеса, у края крыши — толщина.
                let half_w = width / 2.0 + EAVE;
                let rise = half_d.min(half_w) * tan;
                let bottom = height - 0.15;
                let top = height + rise;
                parts.push(paint(
                    ROOF,
                    Shape3::Intersect {
                        shapes: vec![
                            boxed(
                                [0.0, (bottom + top) / 2.0, 0.0],
                                [2.0 * half_w, top - bottom, 2.0 * half_d],
                                0.0,
                            ),
                            plane_through([0.0, cos, sin], [0.0, height, half_d]),
                            plane_through([0.0, cos, -sin], [0.0, height, -half_d]),
                            plane_through([sin, cos, 0.0], [half_w, height, 0.0]),
                            plane_through([-sin, cos, 0.0], [-half_w, height, 0.0]),
                        ],
                        smooth: 0.0,
                    },
                ));
                let on_back = height + (half_d - chimney_z.abs()) * tan;
                let on_side = height + (half_w - chimney_x.abs()) * tan;
                sockets.insert(
                    "труба".to_string(),
                    socket([chimney_x, on_back.min(on_side), chimney_z]),
                );
            }
            _ => {
                // Двускатная: два ската из плит, конёк и фронтоны (стена под скатами).
                let thick = 0.12;
                let length = half_d / cos;
                let rise = depth / 2.0 * tan;
                for side in [1.0, -1.0] {
                    // Середина ската над линией «стена — конёк», приподнятая на половину
                    // толщины вдоль нормали ската.
                    let z = side * (half_d / 2.0);
                    let y = height + (depth / 2.0 - z.abs()) * tan;
                    parts.push(paint(
                        ROOF,
                        moved(
                            [0.0, y + thick / 2.0 * cos, z + side * thick / 2.0 * sin],
                            [side * slope.to_degrees(), 0.0, 0.0],
                            Shape3::Box {
                                size: [width + 2.0 * EAVE, thick, length],
                                round: 0.02,
                            },
                        ),
                    ));
                }
                parts.push(paint(
                    ROOF,
                    boxed(
                        [0.0, height + rise + thick / cos, 0.0],
                        [width + 2.0 * EAVE + 0.1, 0.1, 0.22],
                        0.03,
                    ),
                ));
                parts.push(paint(
                    WALLS,
                    Shape3::Intersect {
                        shapes: vec![
                            boxed(
                                [0.0, height + rise / 2.0 - 0.05, 0.0],
                                [width - 0.04, rise + 0.1, depth - 0.04],
                                0.03,
                            ),
                            plane_through([0.0, cos, sin], [0.0, height, depth / 2.0]),
                            plane_through([0.0, cos, -sin], [0.0, height, -depth / 2.0]),
                        ],
                        smooth: 0.0,
                    },
                ));
                let y = height + (depth / 2.0 - chimney_z.abs()) * tan + thick / cos;
                sockets.insert("труба".to_string(), socket([chimney_x, y, chimney_z]));
            }
        }

        if parts.len() > SPLIT_MAX_PARTS {
            return Err(format!(
                "деталей выходит {}, а можно до {SPLIT_MAX_PARTS}: убавьте этажи или окна",
                parts.len()
            ));
        }

        let walls = match v.choice("стены") {
            "кирпич" => [0.30, 0.09, 0.05],
            "дерево" => [0.28, 0.16, 0.08],
            "камень" => [0.33, 0.32, 0.29],
            _ => [0.58, 0.49, 0.32],
        };
        let roof_color = match v.choice("кровля") {
            "серая" => [0.11, 0.115, 0.13],
            "зелёная" => [0.05, 0.13, 0.07],
            _ => [0.25, 0.045, 0.025],
        };
        Ok(Built {
            shape: Shape3::Union {
                shapes: parts,
                smooth: 0.0,
            },
            materials: vec![
                material("стены", walls),
                material("кровля", roof_color),
                material("отделка", [0.42, 0.40, 0.36]),
                // Износ: стены в пятнах сырости и копоти — темнее и серее.
                material("стены грязные", walls.map(|c| c * 0.5 + 0.015)),
                material("железо", [0.05, 0.05, 0.055]),
            ],
            meshes: Vec::new(),
            shadows: Vec::new(),
            sockets,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::RecipeFile;

    fn house(params: &str, seed: u64) -> Built {
        let text = format!(
            "(format: \"reyvec-recipe\", version: 1, generator: \"дом\", \
             generator_version: 1, seed: {seed}, params: {{{params}}})"
        );
        RecipeFile::parse(&text).unwrap().build().unwrap()
    }

    #[test]
    fn wall_strips_measure_like_the_whole_wall() {
        // Замер 5080: дом на два подъезда — тени 0,95 → 2,38 мс, потому что стена этажа со
        // всеми вырезами была одной деталью. Полосы дают ту же стену.
        let wall = boxed([0.0, 1.5, 2.35], [11.0, 3.0, 0.3], 0.03);
        let cuts: Vec<Shape3> = [-4.1, -1.4, 1.4, 4.1, -5.3]
            .iter()
            .map(|&x| boxed([x, 1.6, 2.5], [0.9, 0.9, 0.22], 0.03))
            .collect();
        let whole = Shape3::Subtract {
            base: Box::new(wall.clone()),
            cut: cuts.clone(),
            smooth: 0.0,
        };
        let strips = wall_strips(wall, cuts, 2.5);
        assert_eq!(strips.len(), 5, "полос");
        let joined = Shape3::Union {
            shapes: strips,
            smooth: 0.0,
        };
        for i in 0..2000 {
            let t = i as f32;
            let p = glam::Vec3::new(
                (t * 0.37).sin() * 6.0,
                1.5 + (t * 0.53).cos() * 1.8,
                2.35 + (t * 0.71).sin() * 0.4,
            );
            let (a, b) = (whole.distance(p), joined.distance(p));
            // Снаружи стены: то же расстояние (внутри стены на стыке полос — меньше, но
            // знак тот же, поверхность одна).
            assert_eq!(a < 0.0, b < 0.0, "{p}: {a} и {b}");
            if a > 0.0 {
                assert!((a - b).abs() < 1e-4, "{p}: {a} и {b}");
            }
        }
        // В сцене полосы — отдельные детали.
        let built = house(
            "\"ширина\": 11.0, \"этажи\": 3.0, \"окна\": 2.0, \"подъезды\": 2.0, \"износ\": 0.7",
            3,
        );
        let parts = crate::shape3d::compile_parts(&built.shape).unwrap().len();
        assert!(parts > 40, "деталей {parts}");
    }

    #[test]
    fn a_house_has_a_socket_for_the_door_every_window_and_the_chimney() {
        let b = house("\"этажи\": 2, \"окна\": 3", 1);
        let names: Vec<&str> = b.sockets.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "дверь",
                "окно 1.1",
                "окно 1.2",
                "окно 1.3",
                "окно 2.1",
                "окно 2.2",
                "окно 2.3",
                "труба",
                "фонарь"
            ]
        );
        // Окна второго этажа — на этаж выше первого, дверь у земли на фасаде.
        let dy = b.sockets["окно 2.1"].at[1] - b.sockets["окно 1.1"].at[1];
        assert!((dy - 2.9).abs() < 1e-4, "{dy}");
        let door = b.sockets["дверь"].at;
        assert_eq!(door[1], 0.0);
        assert!((door[2] - (4.5 / 2.0 - 0.08)).abs() < 1e-5);
    }

    #[test]
    fn sockets_sit_in_the_openings_and_on_the_roof() {
        for roof in ["двускатная", "вальмовая", "плоская"] {
            let b = house(&format!("\"крыша\": \"{roof}\", \"окна\": 2"), 7);
            // Точка окна — внутри проёма: чуть глубже — стена, а в самой точке пусто.
            for (name, s) in &b.sockets {
                let p = glam::Vec3::from(s.at);
                let d = b.shape.distance(p);
                if name.starts_with("окно") || name == "дверь" {
                    // Дверь стоит на земле: проверяем пустоту на полметра выше.
                    let up = if name == "дверь" { 0.5 } else { 0.0 };
                    let air = b.shape.distance(p + glam::Vec3::new(0.0, up, 0.0));
                    assert!(air > 0.0, "{roof}: {name} в стене ({air})");
                    let wall = b.shape.distance(p + glam::Vec3::new(0.0, 0.3, -0.3));
                    assert!(wall < 0.0, "{roof}: за {name} нет стены ({wall})");
                }
                if name == "труба" {
                    // На крыше: чуть ниже — крыша, чуть выше — воздух.
                    assert!(d.abs() < 0.05, "{roof}: труба не на крыше ({d})");
                    let below = b.shape.distance(p - glam::Vec3::new(0.0, 0.1, 0.0));
                    assert!(below < 0.0, "{roof}: под трубой пусто ({below})");
                }
            }
        }
    }

    #[test]
    fn too_many_windows_are_refused_and_seed_moves_only_small_things() {
        let text = "(format: \"reyvec-recipe\", version: 1, generator: \"дом\", \
                    generator_version: 1, params: {\"ширина\": 3, \"окна\": 5})";
        let err = RecipeFile::parse(text).unwrap().build().unwrap_err();
        assert!(err.contains("убавьте окна"), "{err}");
        let a = house("\"окна\": 2", 1);
        let b = house("\"окна\": 2", 2);
        assert_eq!(a.sockets["дверь"], b.sockets["дверь"]);
        assert_eq!(a.sockets.len(), b.sockets.len());
    }

    #[test]
    fn entrances_give_numbered_doors_and_side_windows_face_out() {
        let b = house(
            "\"ширина\": 12, \"подъезды\": 2, \"окна\": 2, \"боковые окна\": true",
            4,
        );
        for name in ["дверь 1", "дверь 2", "фонарь 1", "фонарь 2"] {
            assert!(b.sockets.contains_key(name), "нет «{name}»");
        }
        assert!(!b.sockets.contains_key("дверь"));
        // Двери — посередине своих половин фасада.
        assert!((b.sockets["дверь 1"].at[0] + 3.0).abs() < 1e-4);
        assert!((b.sockets["дверь 2"].at[0] - 3.0).abs() < 1e-4);
        // Окон на этаже: по два у каждой секции.
        assert!(b.sockets.contains_key("окно 2.4"));
        assert!(!b.sockets.contains_key("окно 2.5"));
        let right = b.sockets["окно право 1.1"];
        assert_eq!(right.turn, [0.0, 90.0, 0.0]);
        let p = glam::Vec3::from(right.at);
        assert!(b.shape.distance(p) > 0.0, "окно сбоку в стене");
        assert!(b.shape.distance(p - glam::Vec3::new(0.3, -0.3, 0.0)) < 0.0);
        let left = b.sockets["окно лево 1.1"];
        assert_eq!(left.turn, [0.0, -90.0, 0.0]);
        assert!(left.at[0] < 0.0);
    }

    #[test]
    fn ladder_and_wear_add_iron_dirt_and_chips_without_moving_sockets() {
        let new = house("\"этажи\": 3, \"окна\": 2", 5);
        let old = house(
            "\"этажи\": 3, \"окна\": 2, \"пожарная лестница\": true, \"износ\": 1",
            5,
        );
        assert_eq!(new.sockets, old.sockets);
        let uses =
            |b: &Built, m: u32| format!("{:?}", b.shape).contains(&format!("material: {m},"));
        assert!(!uses(&new, IRON) && !uses(&new, DIRTY));
        assert!(uses(&old, IRON), "нет лестницы");
        assert!(uses(&old, DIRTY), "нет грязных стен");
        // Рядом с правой стеной у заднего угла на высоте второго этажа — железо.
        let p = glam::Vec3::new(6.0 / 2.0 + 0.45, 2.9, -4.5 / 2.0 + 1.0);
        assert!(old.shape.distance(p) < 0.05);
        assert!(new.shape.distance(p) > 0.2);
        // Одноэтажному дому лестница не нужна.
        let low = house("\"этажи\": 1, \"пожарная лестница\": true", 5);
        assert!(!uses(&low, IRON));
    }
}
