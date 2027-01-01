//! Генератор «скала» (Фб.7б): стена обрыва, уступы или отдельный столб из одной
//! формулы поля — слои, трещины и выветривание, запечённые в сетку расстояний (как
//! глина, [`Brick::from_field`](crate::brick3d::Brick::from_field)).
//!
//! Приём подсмотрен у GeoloJS (Max Liebscher, MIT, github.com/maxliebscher/geolojs,
//! `src/outcrop.js`, `banks.js`, `formations/talus.js`): скала — скалярное поле, где
//! слои то выступают (твёрдые), то уходят внутрь (мягкие), вертикальные трещины режут
//! стену на блоки, а шум добавляет неровность. GeoloJS переводит поле в треугольники и
//! упрощает их; нам этого не нужно — поле запекается в сетку и рисуется лучами, тени и
//! затенение в углах берутся из того же поля. Код не перенесён.
//!
//! Скала стоит низом на высоте 0, лицом к +Z, середина основания — в начале координат.

use glam::Vec3;

use super::{Built, Generator, ParamKind, ParamSpec, Rng, Values};
use crate::brick3d::BrickRef;
use crate::material_file::{Color3, MaterialEntry};
use crate::shape3d::Shape3;

/// Генератор скал.
pub struct Cliff;

const PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "вид",
        hint: "Стена — обрыв с ровным верхом, уступы — ступени к зрителю, столб — \
               отдельная башня",
        kind: ParamKind::Choice {
            options: &["стена", "уступы", "столб"],
        },
    },
    ParamSpec {
        name: "порода",
        hint: "Песчаник — толстые слои с уступами и подрезами, известняк — тонкие слои и \
               частые трещины, гранит — крупные округлые глыбы",
        kind: ParamKind::Choice {
            options: &["песчаник", "известняк", "гранит"],
        },
    },
    ParamSpec {
        name: "ширина",
        hint: "Ширина вдоль X (у столба — поперечник)",
        kind: ParamKind::Number {
            default: 10.0,
            min: 2.0,
            max: 40.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "высота",
        hint: "Высота скалы",
        kind: ParamKind::Number {
            default: 5.0,
            min: 1.0,
            max: 30.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "глубина",
        hint: "Толщина скалы от лица назад (у столба не нужна)",
        kind: ParamKind::Number {
            default: 3.0,
            min: 1.0,
            max: 20.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "слой",
        hint: "Толщина одного слоя породы",
        kind: ParamKind::Number {
            default: 0.7,
            min: 0.2,
            max: 3.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "наклон слоёв",
        hint: "Слои не горизонтальны: наклон вдоль стены",
        kind: ParamKind::Number {
            default: 4.0,
            min: -30.0,
            max: 30.0,
            unit: "°",
        },
    },
    ParamSpec {
        name: "трещины",
        hint: "Сколько вертикальных трещин на 10 м стены",
        kind: ParamKind::Number {
            default: 4.0,
            min: 0.0,
            max: 15.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "выветривание",
        hint: "0 — свежий обрыв, 1 — глубокие подрезы мягких слоёв, скруглённые рёбра",
        kind: ParamKind::Number {
            default: 0.4,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "клетка",
        hint: "Шаг сетки, в которую запекается скала: мельче — видны тонкие слои и \
               трещины, но дольше строится и больше памяти",
        kind: ParamKind::Number {
            default: 0.1,
            min: 0.04,
            max: 0.4,
            unit: "м",
        },
    },
];

/// Как порода выглядит в обрыве.
struct Rock {
    color: [f32; 3],
    /// Насколько твёрдые слои выступают над мягкими (доля толщины слоя).
    shelf: f32,
    /// Ширина трещины (доля их шага) и её глубина (доля глубины скалы).
    crack: (f32, f32),
    /// Сила шума поверхности, м.
    rough: f32,
    /// Глыбы (гранит): стена — стопка скруглённых блоков.
    blocks: bool,
}

fn rock(name: &str) -> Rock {
    match name {
        "известняк" => Rock {
            color: [0.394, 0.371, 0.307],
            shelf: 0.18,
            crack: (0.05, 0.22),
            rough: 0.05,
            blocks: false,
        },
        "гранит" => Rock {
            color: [0.246, 0.235, 0.213],
            shelf: 0.0,
            crack: (0.06, 0.3),
            rough: 0.04,
            blocks: true,
        },
        _ => Rock {
            color: [0.301, 0.143, 0.098],
            shelf: 0.35,
            crack: (0.04, 0.18),
            rough: 0.035,
            blocks: false,
        },
    }
}

/// Шум значений в 3D (−1..1), плавный, с наклоном не больше ~2.5 на единицу частоты.
fn hash(i: i32, j: i32, k: i32, seed: u32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x8da6_b343)
        ^ (j as u32).wrapping_mul(0xd816_3841)
        ^ (k as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x1656_67b1);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 32767.5 - 1.0
}

fn noise(p: Vec3, seed: u32) -> f32 {
    let f = p.floor();
    let t = p - f;
    let s = t * t * (Vec3::splat(3.0) - 2.0 * t);
    let (i, j, k) = (f.x as i32, f.y as i32, f.z as i32);
    let mut acc = 0.0;
    for dz in 0..2 {
        for dy in 0..2 {
            for dx in 0..2 {
                let w = (if dx == 1 { s.x } else { 1.0 - s.x })
                    * (if dy == 1 { s.y } else { 1.0 - s.y })
                    * (if dz == 1 { s.z } else { 1.0 - s.z });
                acc += w * hash(i + dx, j + dy, k + dz, seed);
            }
        }
    }
    acc
}

/// Несколько октав шума (−1..1).
fn fbm(p: Vec3, seed: u32, octaves: u32) -> f32 {
    let (mut a, mut f, mut sum, mut norm) = (1.0, 1.0, 0.0, 0.0);
    for o in 0..octaves {
        sum += a * noise(p * f, seed.wrapping_add(o * 7919));
        norm += a;
        a *= 0.5;
        f *= 2.03;
    }
    sum / norm
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn smax(a: f32, b: f32, k: f32) -> f32 {
    -smin(-a, -b, k)
}

/// Всё, что нужно формуле поля: размеры, порода и случайные числа, взятые один раз.
struct Plan {
    kind: String,
    rock: Rock,
    width: f32,
    height: f32,
    depth: f32,
    bed: f32,
    tilt: f32,
    weather: f32,
    /// Трещины: место по X, наклон, глубина (доля).
    joints: Vec<(f32, f32, f32)>,
    /// Твёрдость каждого слоя (0..1) по номеру слоя.
    hard: Vec<f32>,
    seed: u32,
}

impl Plan {
    /// Твёрдость слоя на высоте `h` (по слоям, плавно между ними).
    fn hardness(&self, h: f32) -> f32 {
        let u = (h / self.bed).max(0.0);
        let k = u.floor() as usize;
        let t = u - u.floor();
        let a = self.hard[k.min(self.hard.len() - 1)];
        let b = self.hard[(k + 1).min(self.hard.len() - 1)];
        // Резкий переход у границы слоя — уступ, а не волна.
        let s = ((t - 0.85) / 0.15).clamp(0.0, 1.0);
        a + (b - a) * s * s * (3.0 - 2.0 * s)
    }

    /// Насколько лицо скалы уходит внутрь в точке (мягкие слои, трещины, шум), м.
    fn recess(&self, p: Vec3) -> f32 {
        let r = &self.rock;
        let h = p.y + self.tilt * p.x;
        // Мягкий слой выветривается глубже — под твёрдым остаётся подрез.
        let soft = 1.0 - self.hardness(h);
        let mut cut = soft * r.shelf * self.bed * (0.4 + 1.2 * self.weather);
        for &(x, lean, deep) in &self.joints {
            let d = (p.x - x - lean * p.y).abs();
            let w = r.crack.0 * self.bed * 4.0 * (0.6 + self.weather);
            if d < w {
                let v = 1.0 - d / w;
                cut = cut.max(v * v * deep * self.depth * r.crack.1 * 2.0);
            }
        }
        cut + r.rough * (1.0 + self.weather) * (fbm(p * 1.3, self.seed, 3) + 1.0)
    }

    /// Расстояние до скалы (меньше настоящего: годится для лучей). Множитель 0,7 нужен:
    /// без него (проба Фб.7в) лучи кое-где проскакивали в щели, на стене и столбе
    /// появлялись тёмные точки в пару пикселей.
    fn distance(&self, p: Vec3) -> f32 {
        let (w, hgt, dep) = (self.width, self.height, self.depth);
        let round = (0.08 + 0.4 * self.weather) * self.bed;
        // Верх: неровная линия гребня.
        let crest =
            hgt * (0.9 + 0.1 * fbm(Vec3::new(p.x * 0.25, 0.0, p.z * 0.25), self.seed ^ 5, 3));
        let body = match self.kind.as_str() {
            "столб" => {
                // Башня: круглая в плане, шире у подножия и с подрезами по слоям.
                // Ось столба гуляет, сечение — неровный многоугольник, повёрнутый по
                // высоте по-разному: глыбы не одинаковые «шайбы».
                let r0 =
                    w * 0.5 * (1.0 + 0.12 * fbm(Vec3::new(0.0, p.y * 0.6, 0.0), self.seed ^ 3, 2));
                let taper = 1.0 - 0.25 * (p.y / hgt).clamp(0.0, 1.0);
                let wob = Vec3::new(
                    fbm(Vec3::new(p.y * 0.4, 0.0, 0.0), self.seed ^ 7, 2),
                    0.0,
                    fbm(Vec3::new(0.0, 0.0, p.y * 0.4), self.seed ^ 9, 2),
                ) * (0.12 * w);
                let q = Vec3::new(p.x, 0.0, p.z) - wob;
                let turn = 1.3 * fbm(Vec3::new(0.0, p.y * 0.35, 1.0), self.seed ^ 11, 2);
                let sides = 7;
                let mut poly = f32::MIN;
                for i in 0..sides {
                    let a = turn + i as f32 * std::f32::consts::TAU / sides as f32;
                    poly = poly.max(q.x * a.cos() + q.z * a.sin());
                }
                let circle = q.length();
                let r = r0 * taper;
                let shape = 0.4 * (circle - r) + 0.6 * (poly - r * 0.95);
                let radial = shape + 0.6 * self.recess(Vec3::new(p.x, p.y, p.z));
                let vertical = (p.y - crest * 0.5).abs() - crest * 0.5;
                smax(radial, vertical, round)
            }
            "уступы" => {
                // Ступени: чем ближе к зрителю (+Z), тем ниже. Каждая ступень — своя
                // глыба от задней стенки до своего края, все вместе — объединение: так у
                // подступенка расстояние честное (поле с `floor` по Z рвалось на краю
                // ступени, лучи проскакивали в подступенок).
                let steps = 3;
                let back = -(p.z + dep * 0.5);
                let sides = p.x.abs() - w * 0.5;
                let cut = self.recess(p);
                let mut body = f32::MAX;
                for k in 0..steps {
                    let edge = -dep * 0.5 + dep * (k + 1) as f32 / steps as f32;
                    let top = crest * (1.0 - k as f32 / steps as f32);
                    let face = p.z - edge + cut;
                    let vertical = (p.y - top * 0.5).abs() - top * 0.5;
                    let step = smax(smax(smax(face, back, round), sides, round), vertical, round);
                    body = body.min(step);
                }
                body
            }
            _ => {
                let face = p.z - dep * 0.5 + self.recess(p);
                let back = -(p.z + dep * 0.5);
                let sides = p.x.abs() - w * 0.5 + 0.4 * self.recess(Vec3::new(0.0, p.y, p.z));
                let vertical = (p.y - crest * 0.5).abs() - crest * 0.5;
                smax(smax(smax(face, back, round), sides, round), vertical, round)
            }
        };
        let body = if self.rock.blocks {
            // Гранит: глыбы по горизонтальным трещинам, рёбра сильно скруглены.
            // Щель — только у поверхности (на глубину `deep`), иначе глыбы бы висели.
            let row = (self.bed * 2.0).max(0.5);
            let y = (p.y + self.tilt * p.x).rem_euclid(row) - row * 0.5;
            let g = row * (0.04 + 0.05 * self.weather);
            let deep = row * (0.15 + 0.2 * self.weather);
            // У самого верха щелей нет: тонкая верхняя глыба иначе отрезалась целиком.
            let groove = (row * 0.5 - y.abs() - g)
                .max(-body - deep)
                .max(p.y - crest + row * 0.7);
            smax(body, -groove, row * 0.12)
        } else {
            body
        };
        // Земля под скалой не нужна: снизу её отрезает плоскость чуть ниже 0.
        smax(body, -p.y - 0.2, 0.0) * 0.7
    }
}

/// Клеток в куске сетки по каждой оси (без запаса по краям). Одна сетка — не больше 64
/// точек по стороне (54 клетки и запас по 5), поэтому большая скала режется на куски:
/// клетка остаётся мелкой, а пустые и сплошные куски не хранятся и не считаются лучами.
/// Кусков как можно меньше: замер на RTX 5080 (сцена «скалы», куски по 35 клеток — 15,6 мс)
/// показал, что шаг луча дорог чтением каждого куска.
const TILE_CELLS: u32 = 44;

/// Скала больше куска режется на куски сетки (каждый — свой кирпич), пустые и целиком
/// внутренние куски выбрасываются.
fn bake_tiles(
    lo: Vec3,
    hi: Vec3,
    cell: f32,
    distance: impl Fn(Vec3) -> f32 + Sync,
) -> Result<Vec<Shape3>, String> {
    use crate::brick3d::{Brick, PAD_CELLS};
    let tile = cell * TILE_CELLS as f32;
    let count = ((hi - lo) / tile).ceil().max(Vec3::ONE);
    let (cx, cy, cz) = (count.x as u32, count.y as u32, count.z as u32);
    if cx * cy * cz > 512 {
        return Err(format!(
            "скала выходит из {} кусков сетки: увеличьте клетку",
            cx * cy * cz
        ));
    }
    // Куски одного столбика по X — одна часть объединения: у части сборка программы ставит
    // границу (шар), и луч вдали от столбика не читает его сетки. В сцене каждый кусок —
    // ещё и своя деталь-предмет со своей коробкой в сетке отсева (`compile_parts`).
    let mut out = Vec::new();
    for i in 0..cx {
        let mut column = Vec::new();
        for k in 0..cz {
            for j in 0..cy {
                let a = lo + Vec3::new(i as f32, j as f32, k as f32) * tile;
                let b = (a + Vec3::splat(tile)).min(hi);
                let longest = (b - a).max_element();
                let side = (longest / cell).ceil() as u32 + 2 * PAD_CELLS;
                let brick = Brick::from_field(a, b, side, &distance)?;
                let inside = brick.values.iter().filter(|&&v| v & 0x8000 != 0).count();
                // Пустой кусок (нет «внутри») и сплошной (нет «снаружи») не нужен.
                if inside == 0 || inside == brick.values.len() {
                    continue;
                }
                column.push(Shape3::Brick {
                    brick: BrickRef(std::sync::Arc::new(brick)),
                });
            }
        }
        match column.len() {
            0 => {}
            1 => out.extend(column),
            _ => out.push(Shape3::Union {
                shapes: column,
                smooth: 0.0,
            }),
        }
    }
    Ok(out)
}

impl Generator for Cliff {
    fn name(&self) -> &'static str {
        "скала"
    }

    fn version(&self) -> u32 {
        1
    }

    fn params(&self) -> &'static [ParamSpec] {
        PARAMS
    }

    fn build(&self, _version: u32, seed: u64, v: &Values) -> Result<Built, String> {
        let kind = v.choice("вид").to_string();
        let rock = rock(v.choice("порода"));
        let width = v.number("ширина");
        let height = v.number("высота");
        let depth = if kind == "столб" {
            width
        } else {
            v.number("глубина")
        };
        let bed = v.number("слой");
        let tilt = v.number("наклон слоёв").to_radians().tan();
        let weather = v.number("выветривание");
        let cell = v.number("клетка");
        let root = Rng::new(seed);
        let mut beds = root.split("слои");
        let layers = (height / bed).ceil() as usize + 4 + (width * tilt.abs() / bed) as usize;
        // Твёрдые и мягкие слои чередуются неровно: у песчаника пачки по 1–3.
        let hard = (0..layers).map(|_| beds.unit().powf(0.7)).collect();
        let mut cracks = root.split("трещины");
        let count = (v.number("трещины") * width / 10.0).round() as usize;
        let joints = (0..count)
            .map(|i| {
                let x =
                    -width * 0.5 + width * (i as f32 + 0.5 + cracks.jitter(0.35)) / count as f32;
                (x, cracks.jitter(0.12), cracks.range(0.4, 1.0))
            })
            .collect();
        let plan = Plan {
            kind,
            rock,
            width,
            height,
            depth,
            bed,
            tilt,
            weather,
            joints,
            hard,
            seed: (seed as u32) ^ 0x51ed_270b,
        };
        let pad = 0.5;
        let half = Vec3::new(width * 0.5 + pad, 0.0, depth * 0.5 + pad);
        let lo = Vec3::new(-half.x, -0.3, -half.z);
        let hi = Vec3::new(half.x, height * 1.12 + pad, half.z);
        let tiles = bake_tiles(lo, hi, cell, |p| plan.distance(p))?;
        let color = plan.rock.color;
        let materials = vec![MaterialEntry {
            name: "скала".to_string(),
            color: Color3::Linear(color),
            glow: 0.0,
            grid: false,
            shine: 0.0,
            rough: 0.0,
            solid: None,
            relief: None,
        }];
        Ok(Built {
            shape: Shape3::Paint {
                material: 0,
                shape: Box::new(Shape3::Union {
                    shapes: tiles,
                    smooth: 0.0,
                }),
            },
            materials,
            meshes: Vec::new(),
            shadows: Vec::new(),
            sockets: Default::default(),
        })
    }
}
