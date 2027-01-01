//! Генератор «дерево» (Фб.2, `docs/roadmap/fabrika.md`). Устройство подсмотрено у ez-tree
//! (MIT, github.com/dgreenheck/ez-tree): ствол и ветки нескольких уровней, каждая ветка —
//! цепочка отрезков с изгибом, дети растут вдоль родителя под углом развала и поворачиваются
//! вокруг него «золотым углом», ветки тянутся вверх или вниз. У ez-tree это треугольники
//! и листья-картинки; у нас всё формы SDF: отрезок ветки — усечённый конус, листва — шары
//! (лиственные) или ярусы конусов (ель).
//!
//! Дерево стоит корнем в начале координат и растёт вверх по Y.
//!
//! Цена: каждый отрезок и каждый шар листвы — деталь-предмет, а деталей у формы не больше
//! [`SPLIT_MAX_PARTS`]. Генератор сам урезает листву, если не помещается.

use glam::Vec3;

use super::{Built, Generator, ParamKind, ParamSpec, RecipeMesh, Rng, Values};
use crate::material_file::{Color3, MaterialEntry};
use crate::mesh3d::Mesh3;
use crate::shape3d::{SPLIT_MAX_PARTS, Shape3};

/// Генератор дерева.
pub struct Tree;

const PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "порода",
        hint: "Вид дерева: от него форма кроны, листва, цвет коры",
        kind: ParamKind::Choice {
            options: &["дуб", "берёза", "сосна", "ель", "клён"],
        },
    },
    ParamSpec {
        name: "высота",
        hint: "Высота дерева",
        kind: ParamKind::Number {
            default: 6.0,
            min: 1.5,
            max: 25.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "толщина",
        hint: "Толщина ствола относительно породы: 1 — обычная",
        kind: ParamKind::Number {
            default: 1.0,
            min: 0.4,
            max: 2.5,
            unit: "",
        },
    },
    ParamSpec {
        name: "ветвление",
        hint: "Уровни веток: 1 — только ветки от ствола, 3 — ветки на ветках на ветках",
        kind: ParamKind::Number {
            default: 2.0,
            min: 1.0,
            max: 3.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "ветки",
        hint: "Сколько веток растёт от ствола",
        kind: ParamKind::Number {
            default: 6.0,
            min: 2.0,
            max: 12.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "изгиб",
        hint: "0 — прямые ветки, 1 — корявые",
        kind: ParamKind::Number {
            default: 0.4,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "наклон",
        hint: "Наклон ствола (ветер, склон)",
        kind: ParamKind::Number {
            default: 0.0,
            min: 0.0,
            max: 30.0,
            unit: "°",
        },
    },
    ParamSpec {
        name: "листва",
        hint: "Густота листвы: 0 — голое дерево, 1 — пышное",
        kind: ParamKind::Number {
            default: 0.7,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "сухие",
        hint: "Доля сухих веток без листвы",
        kind: ParamKind::Number {
            default: 0.0,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "осень",
        hint: "0 — летняя листва, 1 — осенняя",
        kind: ParamKind::Number {
            default: 0.0,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "тень кроны",
        hint: "Крона бросает тень на землю (несколько крупных невидимых шаров); без неё \
               дешевле, тень только от веток. С версии 3",
        kind: ParamKind::Flag { default: true },
    },
];

/// Что задаёт порода (как пресеты ez-tree: «Ash Medium», «Pine Large»…).
struct Species {
    /// Толщина ствола у земли, доля высоты.
    trunk_radius: f32,
    /// С какой доли высоты ствола начинаются ветки.
    branch_start: f32,
    /// Угол развала веток от родителя, градусы.
    spread: f32,
    /// Длина ветки первого уровня, доля высоты.
    branch_length: f32,
    /// Ветки к верхушке короче (ель) — 1, одинаковые — 0.
    cone: f32,
    /// Тяга вверх (+) или вниз (−) по длине ветки.
    lift: f32,
    /// Ствол доходит до верха (ель, сосна) или расходится в ветки (дуб).
    leader: bool,
    /// Ярусы хвои конусами вместо шаров листвы.
    needles: bool,
    /// Размер шара листвы, доля высоты.
    clump: f32,
    bark: [f32; 3],
    leaves: [f32; 3],
    autumn: [f32; 3],
}

fn species(name: &str) -> Species {
    match name {
        "берёза" => Species {
            trunk_radius: 0.022,
            branch_start: 0.35,
            spread: 35.0,
            branch_length: 0.32,
            cone: 0.3,
            lift: -0.15,
            leader: true,
            needles: false,
            clump: 0.05,
            bark: [0.78, 0.76, 0.72],
            leaves: [0.16, 0.32, 0.06],
            autumn: [0.70, 0.52, 0.06],
        },
        "сосна" => Species {
            trunk_radius: 0.03,
            branch_start: 0.6,
            spread: 70.0,
            branch_length: 0.22,
            cone: 0.4,
            lift: 0.1,
            leader: true,
            needles: false,
            clump: 0.055,
            bark: [0.36, 0.17, 0.08],
            leaves: [0.05, 0.16, 0.06],
            autumn: [0.05, 0.16, 0.06],
        },
        "ель" => Species {
            trunk_radius: 0.028,
            branch_start: 0.12,
            spread: 80.0,
            branch_length: 0.28,
            cone: 1.0,
            lift: -0.1,
            leader: true,
            needles: true,
            clump: 0.0,
            bark: [0.22, 0.14, 0.09],
            leaves: [0.03, 0.12, 0.05],
            autumn: [0.03, 0.12, 0.05],
        },
        "клён" => Species {
            trunk_radius: 0.032,
            branch_start: 0.3,
            spread: 45.0,
            branch_length: 0.4,
            cone: 0.0,
            lift: 0.25,
            leader: false,
            needles: false,
            clump: 0.065,
            bark: [0.25, 0.20, 0.15],
            leaves: [0.10, 0.28, 0.04],
            autumn: [0.62, 0.12, 0.02],
        },
        // дуб
        _ => Species {
            trunk_radius: 0.045,
            branch_start: 0.3,
            spread: 55.0,
            branch_length: 0.45,
            cone: 0.0,
            lift: 0.05,
            leader: false,
            needles: false,
            clump: 0.065,
            bark: [0.20, 0.14, 0.09],
            leaves: [0.08, 0.22, 0.04],
            autumn: [0.45, 0.25, 0.04],
        },
    }
}

/// Материалы дерева.
const BARK: u32 = 0;
/// Листва — три оттенка, с номера 1.
const LEAVES: u32 = 1;

/// Поворот `turn` (градусы, как у `Move`), который ставит ось Y вдоль `dir`.
pub fn turn_to(dir: Vec3) -> [f32; 3] {
    let d = dir.normalize();
    let a = d.y.clamp(-1.0, 1.0).acos();
    let b = d.x.atan2(d.z);
    [a.to_degrees(), b.to_degrees(), 0.0]
}

/// Любой перпендикуляр к `v`.
fn perpendicular(v: Vec3) -> Vec3 {
    let other = if v.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    v.cross(other).normalize()
}

/// Ветка, которую ещё предстоит вырастить.
struct Branch {
    from: Vec3,
    dir: Vec3,
    length: f32,
    radius: f32,
    level: u32,
    dead: bool,
}

struct Grower<'a> {
    sp: &'a Species,
    levels: u32,
    children: usize,
    /// Детей у веток первого уровня и глубже (подобрано под предел деталей).
    sub_children: usize,
    gnarl: f32,
    foliage: f32,
    dead_share: f32,
    height: f32,
    /// Ствол ели прямой (версия 4): ярусы хвои стоят по прямой `up`, изогнутый ствол
    /// выходил из них сбоку.
    straight_trunk: bool,
    /// Конец ствола (ставит `grow` для уровня 0).
    trunk_tip: Vec3,
    wood: Vec<Shape3>,
    /// Шары листвы: середина, радиус, оттенок. Ставятся после дерева, сколько влезет.
    clumps: Vec<(Vec3, f32, u32)>,
}

/// Отрезков в ветке уровня `level` (0 — ствол).
fn segments_of(level: u32) -> usize {
    match level {
        0 => 5,
        1 => 4,
        2 => 3,
        _ => 2,
    }
}

/// Сколько отрезков коры даст дерево: ствол, `children` веток от него и по `sub` детей
/// у каждой ветки глубже, до уровня `levels`.
fn wood_parts(levels: u32, children: usize, sub: usize) -> usize {
    let mut total = segments_of(0);
    let mut count = 1;
    for level in 1..=levels {
        count *= if level == 1 { children } else { sub };
        total += count * segments_of(level);
    }
    total
}

/// Кора — не больше этой доли предела деталей: остальное листве.
const WOOD_SHARE: usize = SPLIT_MAX_PARTS * 2 / 3;

/// Версия 2: сколько отрезков коры можно густому дереву (листва 1) и голому (листва 0).
/// Под листвой мелких веток не видно, а каждая — своя деталь, своя тень и свой край:
/// замер на RTX 5080 (2026-12-27) — девять деревьев версии 1 стоили 6,9 мс.
const WOOD_LEAFY: f32 = 56.0;
const WOOD_BARE: f32 = 120.0;
/// Версия 2: купы листвы сливаются в столько шаров (густое дерево; у редкого меньше).
const CLUMPS_MAX: f32 = 26.0;
const CLUMPS_MIN: f32 = 8.0;

/// Уровни и дети веток глубже первого, чтобы кора влезла в `budget` отрезков: сначала
/// меньше детей (4 → 2), потом меньше уровней.
fn plan(levels: u32, children: usize, budget: usize) -> (u32, usize) {
    let mut levels = levels;
    loop {
        for sub in (2..=4).rev() {
            if wood_parts(levels, children, sub) <= budget {
                return (levels, sub);
            }
        }
        if levels <= 1 {
            return (1, 2);
        }
        levels -= 1;
    }
}

fn segment(a: Vec3, b: Vec3, ra: f32, rb: f32) -> Shape3 {
    let d = b - a;
    Shape3::Move {
        at: ((a + b) * 0.5).to_array(),
        turn: turn_to(d),
        scale: 1.0,
        shape: Box::new(Shape3::Paint {
            material: BARK,
            shape: Box::new(Shape3::Cone {
                height: d.length(),
                bottom: ra,
                top: rb,
                round: 0.0,
            }),
        }),
    }
}

impl Grower<'_> {
    fn grow(&mut self, b: Branch, rng: &mut Rng) {
        let segments = segments_of(b.level);
        let seg_len = b.length / segments as f32;
        let mut points = vec![b.from];
        let mut radii = vec![b.radius];
        let mut dir = b.dir.normalize();
        let mut p = b.from;
        for i in 1..=segments {
            // Изгиб: случайный поворот направления, сильнее у тонких веток.
            let wobble = if b.level == 0 && self.straight_trunk {
                0.0
            } else {
                self.gnarl * (0.15 + 0.12 * b.level as f32)
            };
            let side = perpendicular(dir);
            let around = dir.cross(side);
            dir = (dir + side * rng.jitter(wobble) + around * rng.jitter(wobble)).normalize();
            // Тяга вверх или вниз растёт к концу ветки.
            if b.level > 0 {
                dir = (dir + Vec3::Y * self.sp.lift * 0.5).normalize();
            }
            p += dir * seg_len;
            points.push(p);
            let t = i as f32 / segments as f32;
            let tip = if b.level == 0 && self.sp.leader {
                0.08
            } else {
                0.3
            };
            radii.push(b.radius * (1.0 - t * (1.0 - tip)));
        }
        if b.level == 0 {
            self.trunk_tip = p;
        }
        for i in 0..segments {
            // Отрезки чуть заходят друг в друга, чтобы на изгибе не было щели.
            let a = points[i];
            let c = points[i + 1];
            let back = (c - a).normalize() * radii[i] * 0.5;
            let start = if i == 0 { a } else { a - back };
            self.wood
                .push(segment(start, c, radii[i], radii[i + 1].max(0.004)));
        }

        // Хвоя ели: ярусы конусов вдоль веток первого уровня не нужны — ель одевается
        // целиком ярусами вокруг ствола (см. build).
        let last = b.level >= self.levels;
        if !b.dead && !self.sp.needles && (last || b.level >= 1) {
            let count = if last { 4 } else { 2 };
            for k in 0..count {
                let t = 1.0 - k as f32 * 0.22;
                let idx = ((segments as f32 * t).round() as usize).min(segments);
                let size = self.sp.clump * self.height * rng.range(0.7, 1.2);
                let at = points[idx]
                    + Vec3::new(rng.jitter(size), rng.jitter(size), rng.jitter(size)) * 0.4;
                if rng.chance(self.foliage.sqrt()) {
                    self.clumps
                        .push((at, size * (0.5 + 0.5 * self.foliage), rng.pick(3) as u32));
                }
            }
        }
        if last {
            return;
        }

        // Дети: вдоль ветки от начала ветвления до конца, «золотой угол» вокруг родителя.
        let n = if b.level == 0 {
            self.children
        } else {
            self.sub_children
        };
        let start = if b.level == 0 {
            self.sp.branch_start
        } else {
            0.3
        };
        let mut azimuth = rng.range(0.0, std::f32::consts::TAU);
        for k in 0..n {
            let t = start + (1.0 - start) * (k as f32 + rng.range(0.2, 0.8)) / n as f32;
            let t = t.min(0.97);
            let pos = t * segments as f32;
            let i = (pos.floor() as usize).min(segments - 1);
            let f = pos - i as f32;
            let at = points[i].lerp(points[i + 1], f);
            let axis = (points[i + 1] - points[i]).normalize();
            let parent_r = radii[i] + (radii[i + 1] - radii[i]) * f;
            azimuth += 2.399_963; // золотой угол
            let side = perpendicular(axis);
            let around = axis.cross(side);
            let out = side * azimuth.cos() + around * azimuth.sin();
            let spread = (self.sp.spread + rng.jitter(10.0)).to_radians();
            let child_dir = (axis * spread.cos() + out * spread.sin()).normalize();
            // Ель и сосна: ветки к верхушке короче.
            let shorten = 1.0 - self.sp.cone * t * 0.85;
            let length = if b.level == 0 {
                self.sp.branch_length * self.height * shorten * rng.range(0.8, 1.15)
            } else {
                b.length * 0.5 * rng.range(0.75, 1.1)
            };
            self.grow(
                Branch {
                    from: at,
                    dir: child_dir,
                    length,
                    radius: (parent_r * 0.6).max(0.006),
                    level: b.level + 1,
                    dead: b.dead || rng.chance(self.dead_share),
                },
                rng,
            );
        }
    }
}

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

/// Версия 3: больше куп одного оттенка в сетку не идёт.
const MAX_CLUMPS: usize = 400;

/// Версия 3: куп в одной сетке — 12 шаров по 1280 граней вблизи влезают в
/// [`crate::mesh3d::MAX_POSED_TRIANGLES`] (купы собираются каждый кадр).
const CLUMPS_PER_MESH: usize = 12;

/// Сливает купы листвы в `target` шаров (k-средних по серединам, несколько проходов):
/// шар — в середине своих куп, по объёму чуть пышнее их суммы, но не меньше их разлёта.
fn merge_clumps(clumps: &[(Vec3, f32, u32)], target: usize) -> Vec<(Vec3, f32, u32)> {
    if clumps.len() <= target || target == 0 {
        return clumps.to_vec();
    }
    let step = clumps.len() as f32 / target as f32;
    let mut centers: Vec<Vec3> = (0..target)
        .map(|k| clumps[((k as f32 + 0.5) * step) as usize].0)
        .collect();
    let mut owner = vec![0usize; clumps.len()];
    for _ in 0..6 {
        for (i, c) in clumps.iter().enumerate() {
            owner[i] = (0..centers.len())
                .min_by(|&a, &b| {
                    let da = centers[a].distance_squared(c.0);
                    let db = centers[b].distance_squared(c.0);
                    da.total_cmp(&db)
                })
                .unwrap_or(0);
        }
        for (k, center) in centers.iter_mut().enumerate() {
            let (sum, weight) = clumps.iter().zip(&owner).filter(|(_, o)| **o == k).fold(
                (Vec3::ZERO, 0.0),
                |(s, w), (c, _)| {
                    let v = c.1 * c.1 * c.1;
                    (s + c.0 * v, w + v)
                },
            );
            if weight > 0.0 {
                *center = sum / weight;
            }
        }
    }
    let mut out = Vec::with_capacity(target);
    for (k, &center) in centers.iter().enumerate() {
        let mine: Vec<&(Vec3, f32, u32)> = clumps
            .iter()
            .zip(&owner)
            .filter(|(_, o)| **o == k)
            .map(|(c, _)| c)
            .collect();
        let Some(first) = mine.first() else {
            continue;
        };
        let volume: f32 = mine.iter().map(|c| c.1 * c.1 * c.1).sum();
        let spread = mine
            .iter()
            .map(|c| c.0.distance(center) + c.1)
            .fold(0.0, f32::max);
        let radius = (volume.cbrt() * 1.25).max(spread * 0.8);
        out.push((center, radius, first.2));
    }
    out
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

impl Generator for Tree {
    fn name(&self) -> &'static str {
        "дерево"
    }

    fn version(&self) -> u32 {
        4
    }

    fn params(&self) -> &'static [ParamSpec] {
        PARAMS
    }

    fn build(&self, version: u32, seed: u64, v: &Values) -> Result<Built, String> {
        let sp = species(v.choice("порода"));
        let height = v.number("высота");
        let lean = v.number("наклон").to_radians();
        let root = Rng::new(seed);
        let mut lean_rng = root.split("наклон");
        let lean_dir = lean_rng.range(0.0, std::f32::consts::TAU);
        let up = Vec3::new(
            lean.sin() * lean_dir.cos(),
            lean.cos(),
            lean.sin() * lean_dir.sin(),
        );
        // У ели ветки спрятаны под ярусами хвои и только протыкали бы их: один ствол.
        let children = if sp.needles {
            0
        } else {
            v.number("ветки").round() as usize
        };
        let foliage = v.number("листва");
        // Версия 1 — прежнее дерево (до 2/3 предела деталей на кору, каждая купа — свой
        // шар); версия 2 — дешёвое: меньше мелких веток под листвой, купы слиты.
        let wood_budget = if version >= 2 {
            let dead = v.number("сухие");
            let bare = (1.0 - foliage).max(dead);
            (WOOD_LEAFY + (WOOD_BARE - WOOD_LEAFY) * bare) as usize
        } else {
            WOOD_SHARE
        };
        let (levels, sub_children) =
            plan(v.number("ветвление").round() as u32, children, wood_budget);
        let mut g = Grower {
            sp: &sp,
            levels,
            children,
            sub_children,
            gnarl: v.number("изгиб"),
            foliage,
            dead_share: v.number("сухие"),
            height,
            straight_trunk: version >= 4 && sp.needles,
            trunk_tip: Vec3::ZERO,
            wood: Vec::new(),
            clumps: Vec::new(),
        };
        // Версия 4: ствол ели кончается внутри верхнего яруса, а не торчит над ним.
        let trunk_len = if version >= 4 && sp.needles {
            height * 0.85
        } else if sp.leader {
            height
        } else {
            height * 0.6
        };
        let mut rng = root.split("ветки");
        g.grow(
            Branch {
                from: Vec3::new(0.0, -0.05, 0.0),
                dir: up,
                length: trunk_len,
                radius: sp.trunk_radius * height * v.number("толщина"),
                level: 0,
                dead: false,
            },
            &mut rng,
        );
        debug_assert!(g.wood.len() <= WOOD_SHARE);
        // Версия 4: у сосны и берёзы (ствол до верха) на конце ствола веток нет, и голая
        // верхушка торчала над кроной — накрываем её двумя купами. Свой поток
        // случайности: ветки и прочие купы те же, что в версии 3.
        if version >= 4 && sp.leader && !sp.needles && foliage > 0.0 {
            let mut top = root.split("верхушка");
            let tip = g.trunk_tip;
            for (k, drop) in [0.0f32, 0.07].into_iter().enumerate() {
                let size = sp.clump * height * (1.25 - 0.15 * k as f32) * (0.5 + 0.5 * foliage);
                let at = tip - up * (drop * height)
                    + Vec3::new(top.jitter(size), 0.0, top.jitter(size)) * 0.3;
                g.clumps.push((at, size, top.pick(3) as u32));
            }
        }
        if version == 2 {
            let target = (CLUMPS_MIN + (CLUMPS_MAX - CLUMPS_MIN) * foliage).round() as usize;
            g.clumps = merge_clumps(&g.clumps, target);
        }
        let mut out = std::mem::take(&mut g.wood);
        let room = SPLIT_MAX_PARTS - out.len();

        let mut meshes: Vec<RecipeMesh> = Vec::new();
        let mut shadows: Vec<Shape3> = Vec::new();
        // Листва: шары или ярусы хвои; сколько влезет в предел деталей.
        let mut leaf_rng = root.split("листва");
        let mut leaves: Vec<Shape3> = Vec::new();
        if sp.needles && g.foliage > 0.0 {
            let tiers = (4.0 + 6.0 * g.foliage).round() as usize;
            for k in 0..tiers {
                let t = k as f32 / tiers as f32;
                // Версия 4: нижний ярус чуть выше — у самой земли край его тени выходил
                // резким и ступенчатым.
                let low = if version >= 4 { 0.2 } else { 0.15 };
                let y = height * (low + (0.97 - low) * t);
                let r = height * 0.27 * (1.0 - t * 0.9) * (0.7 + 0.3 * g.foliage);
                let h = height * 0.22 * (1.0 - t * 0.4);
                let at = up * y;
                leaves.push(Shape3::Move {
                    at: (at + Vec3::Y * leaf_rng.jitter(0.03 * height)).to_array(),
                    turn: [0.0, leaf_rng.range(0.0, 360.0), 0.0],
                    scale: 1.0,
                    shape: Box::new(Shape3::Paint {
                        material: LEAVES + leaf_rng.pick(3) as u32,
                        shape: Box::new(Shape3::Cone {
                            height: h,
                            bottom: r,
                            top: 0.0,
                            round: 0.02,
                        }),
                    }),
                });
            }
        } else if version >= 3 {
            // Версия 3 (Фб.2в): купы — сетками из треугольников, по одной на оттенок; в
            // поле расстояний их нет, поэтому и предел деталей их не касается.
            for shade in 0..3 {
                let spheres: Vec<[f32; 4]> = g
                    .clumps
                    .iter()
                    .filter(|c| c.2 == shade)
                    .take(MAX_CLUMPS)
                    .map(|&(at, r, _)| [at.x, at.y, at.z, r])
                    .collect();
                // По [`CLUMPS_PER_MESH`] куп в сетке: так и вблизи (подробность 3) сетка
                // не упирается в предел треугольников.
                for chunk in spheres.chunks(CLUMPS_PER_MESH) {
                    meshes.push(RecipeMesh {
                        material: LEAVES + shade,
                        mesh: Mesh3::Clumps {
                            spheres: chunk.to_vec(),
                            detail: 2,
                        },
                    });
                }
            }
            if v.flag("тень кроны") && !g.clumps.is_empty() {
                shadows.extend(
                    g.clumps
                        .iter()
                        .map(|&(at, r, _)| Shape3::Sphere { radius: r * 0.6 }.at(at.to_array())),
                );
            }
        } else {
            for &(at, r, shade) in &g.clumps {
                leaves.push(Shape3::Move {
                    at: at.to_array(),
                    turn: [0.0, 0.0, 0.0],
                    scale: 1.0,
                    shape: Box::new(Shape3::Paint {
                        material: LEAVES + shade,
                        shape: Box::new(Shape3::Sphere { radius: r }),
                    }),
                });
            }
        }
        if leaves.len() > room {
            // Урезаем равномерно, а не хвост: иначе пропадёт листва последних веток.
            let keep = room as f32 / leaves.len() as f32;
            let mut acc = 0.0;
            leaves.retain(|_| {
                acc += keep;
                if acc >= 1.0 {
                    acc -= 1.0;
                    true
                } else {
                    false
                }
            });
        }
        out.extend(leaves);

        let autumn = v.number("осень");
        let leaf = mix(sp.leaves, sp.autumn, autumn);
        let shade = |k: f32| leaf.map(|c| (c * k).min(1.0));
        let materials = vec![
            material("кора", sp.bark),
            material("листва", leaf),
            material("листва тёмная", shade(0.75)),
            material("листва светлая", shade(1.25)),
        ];
        Ok(Built {
            shape: Shape3::Union {
                shapes: out,
                smooth: 0.0,
            },
            materials,
            meshes,
            shadows,
            sockets: Default::default(),
        })
    }
}
