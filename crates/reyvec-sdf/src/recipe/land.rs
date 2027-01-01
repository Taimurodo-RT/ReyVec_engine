//! Генератор «местность» (Фб.8): земля ползунками — холмы, горы, остров, долина с рекой,
//! плато уступами. Рецепт ставят в землю сцены (`terrain: (land: (…, shape:
//! Recipe(model: "местность/остров")))`): карта высот берёт высоту каждой точки у
//! [`Land::height`]. Сам рецепт как модель (в «Ассетах», в `Use`) — маленький макет
//! этой земли 4 × 4 м, чтобы видеть её на миниатюре.
//!
//! Приёмы — из статьи Амита Патела «Making maps with noise functions» (Red Blob Games,
//! redblobgames.com/maps/terrain-from-noise, примеры кода — Apache 2.0): высота —
//! слои шума, каждый вдвое мельче («октавы»); степень поднимает вершины и расширяет
//! низины («redistribution»); гребни гор — «ridged noise» `1 − |2n − 1|`; остров —
//! смесь шума с расстоянием от середины («island shaping»); террасы — округление
//! высоты до ступеней. Код написан заново под наши ручки.

use glam::Vec3;

use super::{Built, Generator, ParamKind, ParamSpec, Rng, Values};
use crate::material_file::{Color3, MaterialEntry};
use crate::shape3d::Shape3;

/// Генератор местности.
pub struct LandGen;

/// Имя генератора в рецепте.
pub const NAME: &str = "местность";

const KINDS: &[&str] = &["холмы", "горы", "остров", "долина", "плато"];

const PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "вид",
        hint: "Холмы — мягкие волны; горы — острые гребни; остров — суша посередине, \
               к краям уходит под воду; долина — горы по бокам, ровное дно с руслом реки; \
               плато — ровные столы с крутыми уступами",
        kind: ParamKind::Choice { options: KINDS },
    },
    ParamSpec {
        name: "высота",
        hint: "Насколько вершины выше низин",
        kind: ParamKind::Number {
            default: 24.0,
            min: 1.0,
            max: 200.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "низ",
        hint: "Высота низин (у острова и долины — уровень берега и дна; под водой — ниже)",
        kind: ParamKind::Number {
            default: 0.0,
            min: -50.0,
            max: 50.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "ширина",
        hint: "Ширина одного холма или горы: больше — плавнее и крупнее",
        kind: ParamKind::Number {
            default: 80.0,
            min: 5.0,
            max: 800.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "неровность",
        hint: "Сколько мелких бугров на крупных: 0 — гладко, 1 — каменисто",
        kind: ParamKind::Number {
            default: 0.5,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "острота",
        hint: "Больше 1 — низины шире и ровнее, вершины острее; меньше 1 — всё вздуто",
        kind: ParamKind::Number {
            default: 1.4,
            min: 0.4,
            max: 4.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "террасы",
        hint: "Ступеней по высоте: 0 — без ступеней (у плато тогда 4)",
        kind: ParamKind::Number {
            default: 0.0,
            min: 0.0,
            max: 16.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "размер",
        hint: "Остров — его радиус; долина — ширина дна между склонами",
        kind: ParamKind::Number {
            default: 90.0,
            min: 10.0,
            max: 2000.0,
            unit: "м",
        },
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Hills,
    Mountains,
    Island,
    Valley,
    Plateau,
}

/// Земля по рецепту: высота в любой точке (x, z), метры.
#[derive(Clone, Debug, PartialEq)]
pub struct Land {
    kind: Kind,
    seed: u32,
    /// Второе зерно: изгибы русла долины.
    bend_seed: u32,
    height: f32,
    low: f32,
    scale: f32,
    /// Во сколько ниже каждая следующая октава.
    gain: f32,
    sharp: f32,
    terraces: u32,
    size: f32,
}

/// Октав шума: мельче шага карты всё равно не видно.
const OCTAVES: u32 = 6;

fn hash(seed: u32, x: i32, y: i32) -> f32 {
    let mut h = seed
        .wrapping_mul(0x9e37_79b9)
        .wrapping_add((x as u32).wrapping_mul(0x85eb_ca6b))
        .wrapping_add((y as u32).wrapping_mul(0xc2b2_ae35));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Плавная ступень 0 → 1 (пятой степени: без изломов у склонов).
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Гладкий шум от 0 до 1.
fn noise(seed: u32, x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (tx, ty) = (fade(x - ix), fade(y - iy));
    let (ix, iy) = (ix as i32, iy as i32);
    let a = hash(seed, ix, iy);
    let b = hash(seed, ix + 1, iy);
    let c = hash(seed, ix, iy + 1);
    let d = hash(seed, ix + 1, iy + 1);
    let top = a + (b - a) * tx;
    let bottom = c + (d - c) * tx;
    top + (bottom - top) * ty
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Land {
    /// Земля по проверенным ручкам рецепта.
    pub fn new(seed: u64, v: &Values) -> Self {
        let kind = match v.choice("вид") {
            "горы" => Kind::Mountains,
            "остров" => Kind::Island,
            "долина" => Kind::Valley,
            "плато" => Kind::Plateau,
            _ => Kind::Hills,
        };
        let root = Rng::new(seed);
        let seed = (root.split("рельеф").next_u64() >> 32) as u32;
        let bend_seed = (root.split("русло").next_u64() >> 32) as u32;
        let terraces = v.number("террасы").round() as u32;
        Self {
            kind,
            seed,
            bend_seed,
            height: v.number("высота"),
            low: v.number("низ"),
            scale: v.number("ширина"),
            gain: 0.3 + 0.35 * v.number("неровность"),
            sharp: v.number("острота"),
            terraces: if kind == Kind::Plateau && terraces == 0 {
                4
            } else {
                terraces
            },
            size: v.number("размер"),
        }
    }

    /// Слои шума от 0 до 1; `ridged` — гребни (`1 − |2n − 1|`) вместо волн.
    fn fbm(&self, x: f32, z: f32, ridged: bool) -> f32 {
        let (mut sum, mut amp, mut total, mut f) = (0.0, 1.0, 0.0, 1.0 / self.scale);
        for o in 0..OCTAVES {
            let s = self.seed.wrapping_add(o.wrapping_mul(0x68e3_1da4));
            let n = noise(s, x * f + o as f32 * 17.3, z * f - o as f32 * 9.1);
            let n = if ridged {
                let r = 1.0 - (2.0 * n - 1.0).abs();
                r * r
            } else {
                n
            };
            sum += n * amp;
            total += amp;
            amp *= self.gain;
            f *= 2.0;
        }
        sum / total
    }

    /// Середина русла долины по x на глубине z: плавные изгибы.
    fn river_x(&self, z: f32) -> f32 {
        let wave = self.size * 0.8;
        let t = z / (self.scale * 2.5);
        (noise(self.bend_seed, t, 0.5) - 0.5) * 2.0 * wave
    }

    /// Высота земли в точке (x, z), м.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let e = match self.kind {
            Kind::Hills | Kind::Plateau => self.fbm(x, z, false),
            Kind::Mountains => {
                let hills = self.fbm(x, z, false);
                let ridges = self.fbm(x, z, true);
                // Гребни поверх холмов: у подножий — холмы, выше — острые хребты.
                hills * 0.35 + ridges * 0.65 * smoothstep(0.2, 0.6, hills)
            }
            Kind::Island => {
                let d = (x * x + z * z).sqrt() / self.size;
                // Шум «поднимается» к середине и тонет к краям; за радиусом — дно.
                let e = self.fbm(x, z, false);
                (0.5 * e + 0.6 * (1.0 - d * d) - 0.15).max(-0.3)
            }
            Kind::Valley => {
                let d = (x - self.river_x(z)).abs();
                let half = self.size * 0.5;
                let slopes = smoothstep(half, half + self.scale, d);
                let e = self.fbm(x, z, false);
                // Дно — почти ровное (чуть шума), склоны поднимаются к горам по бокам;
                // русло — канава посередине дна.
                let floor = 0.04 * e;
                let river = -0.06 * (1.0 - smoothstep(0.0, half * 0.18, d));
                floor + river + slopes * (0.15 + 0.85 * e)
            }
        };
        // Степень — только для суши; под водой — как есть.
        let mut e = if e > 0.0 { e.powf(self.sharp) } else { e };
        if self.terraces > 0 && e > 0.0 {
            let n = self.terraces as f32;
            let q = e * n;
            let f = q.floor();
            // Ровный стол и крутой уступ в последней пятой части ступени.
            e = (f + smoothstep(0.8, 1.0, q - f)) / n;
        }
        self.low + self.height * e
    }

    /// Квадрат, который стоит показать на макете: остров и долина — целиком.
    pub fn preview_area(&self) -> f32 {
        match self.kind {
            Kind::Island => self.size * 2.6,
            Kind::Valley => (self.size + self.scale * 2.0) * 2.0,
            _ => self.scale * 4.0,
        }
    }
}

/// Ширина макета, м.
const PREVIEW: f32 = 4.0;
/// Точек макета по длинной стороне.
const PREVIEW_SIDE: u32 = 64;

impl Generator for LandGen {
    fn name(&self) -> &'static str {
        NAME
    }

    fn version(&self) -> u32 {
        1
    }

    fn params(&self) -> &'static [ParamSpec] {
        PARAMS
    }

    fn build(&self, _version: u32, seed: u64, values: &Values) -> Result<Built, String> {
        use crate::brick3d::{Brick, BrickRef};
        let land = Land::new(seed, values);
        let k = PREVIEW / land.preview_area();
        let half = PREVIEW * 0.5;
        let h = |x: f32, z: f32| land.height(x / k, z / k) * k;
        let (mut lo_y, mut hi_y) = (f32::MAX, f32::MIN);
        for j in 0..=32 {
            for i in 0..=32 {
                let x = -half + PREVIEW * i as f32 / 32.0;
                let z = -half + PREVIEW * j as f32 / 32.0;
                let y = h(x, z);
                lo_y = lo_y.min(y);
                hi_y = hi_y.max(y);
            }
        }
        // Макет — кусок земли с ровным низом на 0.15 м под самой низкой точкой.
        let bottom = lo_y - 0.15;
        let lo = Vec3::new(-half, bottom, -half);
        let hi = Vec3::new(half, hi_y + 0.05, half);
        let field = |p: Vec3| {
            let ground = p.y - h(p.x, p.z);
            let side = (p.x.abs() - half).max(p.z.abs() - half).max(bottom - p.y);
            ground.max(side)
        };
        let brick = Brick::from_field(lo, hi, PREVIEW_SIDE, field)?;
        let shape = Shape3::Move {
            at: [0.0, -bottom, 0.0],
            turn: [0.0; 3],
            scale: 1.0,
            shape: Box::new(Shape3::Paint {
                material: 0,
                shape: Box::new(Shape3::Brick {
                    brick: BrickRef(std::sync::Arc::new(brick)),
                }),
            }),
        };
        Ok(Built {
            shape,
            materials: vec![MaterialEntry {
                name: "земля".into(),
                color: Color3::Linear([0.22, 0.32, 0.12]),
                glow: 0.0,
                grid: false,
                shine: 0.0,
                rough: 0.0,
                solid: None,
                relief: None,
            }],
            meshes: Vec::new(),
            shadows: Vec::new(),
            sockets: Default::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::check_values;
    use super::*;
    use std::collections::BTreeMap;

    fn land(kind: &str, extra: &[(&str, f32)]) -> Land {
        let mut p = BTreeMap::new();
        p.insert("вид".to_owned(), super::super::Value::Text(kind.into()));
        for (k, v) in extra {
            p.insert((*k).to_owned(), super::super::Value::Number(*v));
        }
        Land::new(7, &check_values(PARAMS, &p).unwrap())
    }

    fn range(l: &Land, area: f32) -> (f32, f32) {
        let mut out = (f32::MAX, f32::MIN);
        for j in 0..=64 {
            for i in 0..=64 {
                let x = -area * 0.5 + area * i as f32 / 64.0;
                let z = -area * 0.5 + area * j as f32 / 64.0;
                let y = l.height(x, z);
                assert!(y.is_finite());
                out = (out.0.min(y), out.1.max(y));
            }
        }
        out
    }

    #[test]
    fn every_kind_stays_between_its_low_and_high() {
        for kind in KINDS {
            let l = land(kind, &[]);
            let (lo, hi) = range(&l, 400.0);
            assert!(hi > lo + 3.0, "{kind}: земля почти плоская ({lo}…{hi})");
            assert!(hi <= 24.0 + 0.01, "{kind}: выше вершин ({hi})");
            let floor = if *kind == "остров" || *kind == "долина" {
                -24.0
            } else {
                -0.01
            };
            assert!(lo >= floor, "{kind}: ниже низа ({lo})");
        }
    }

    #[test]
    fn island_is_land_in_the_middle_and_sea_far_away() {
        let l = land("остров", &[("размер", 60.0)]);
        assert!(l.height(0.0, 0.0) > 2.0, "{}", l.height(0.0, 0.0));
        for a in 0..8 {
            let t = a as f32 * std::f32::consts::FRAC_PI_4;
            assert!(l.height(150.0 * t.cos(), 150.0 * t.sin()) < 0.0);
        }
    }

    #[test]
    fn valley_floor_is_low_and_its_sides_are_high() {
        let l = land("долина", &[("размер", 60.0), ("ширина", 50.0)]);
        for z in [-100.0, 0.0, 100.0] {
            let c = l.river_x(z);
            assert!(l.height(c, z) < 1.5, "дно на z={z}: {}", l.height(c, z));
            let side = l.height(c + 150.0, z).max(l.height(c - 150.0, z));
            assert!(side > 4.0, "склон на z={z}: {side}");
        }
    }

    #[test]
    fn terraces_make_flat_steps() {
        let l = land("плато", &[]);
        let mut levels: Vec<f32> = (0..400)
            .map(|i| l.height(i as f32 * 0.7, 13.0))
            .map(|y| (y / 24.0 * 4.0).round())
            .collect();
        levels.dedup();
        assert!(levels.len() >= 2, "ступеней нет");
        // Большая часть точек — на столах: высота почти ровно на ступени.
        let flat = (0..400)
            .map(|i| l.height(i as f32 * 0.7, 13.0) / 24.0 * 4.0)
            .filter(|q| (q - q.round()).abs() < 0.02)
            .count();
        assert!(flat > 200, "на столах только {flat} из 400");
    }

    #[test]
    fn seed_changes_the_land_and_the_preview_builds() {
        let a = land("холмы", &[]);
        let mut p = BTreeMap::new();
        p.insert("вид".to_owned(), super::super::Value::Text("холмы".into()));
        let b = Land::new(8, &check_values(PARAMS, &p).unwrap());
        assert_ne!(a.height(10.0, 10.0), b.height(10.0, 10.0));
        for kind in KINDS {
            let mut p = BTreeMap::new();
            p.insert("вид".to_owned(), super::super::Value::Text((*kind).into()));
            let v = check_values(PARAMS, &p).unwrap();
            let built = LandGen.build(1, 3, &v).unwrap();
            let (lo, hi) = built.shape.bounds_box().unwrap();
            assert!(lo.y > -0.6 && hi.y < 4.0, "{kind}: макет {lo}…{hi}");
            assert!((hi.x - lo.x) > 3.5, "{kind}");
        }
    }
}
