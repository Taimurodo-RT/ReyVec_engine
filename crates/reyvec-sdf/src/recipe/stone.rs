//! Генератор «камни» (Фб.7): валуны, плиты и обломки трёх пород — один камень или
//! россыпь вокруг первого.
//!
//! Приём подсмотрен у GeoloJS (Max Liebscher, MIT, github.com/maxliebscher/geolojs,
//! `src/piece.js`): камень — округлое тело, у которого отрезаны куски плоскостями
//! трещин. Чем сильнее выветривание и чем дольше камень катала вода, тем мягче рёбра
//! и тем меньше от трещин остаётся. Порода решает, как камень трескается: песчаник —
//! слоями с уступами, известняк — острыми гранями и ямками, гранит — крупными
//! округлыми глыбами. Код не перенесён: у GeoloJS вершины сетки сдвигаются по формуле,
//! а у нас то же самое собрано из форм — скруглённая коробка (или стопка коробок-слоёв),
//! пересечённая с полупространствами `Plane` с плавным швом, — и рисуется лучами.
//!
//! Камень лежит на земле (низ на высоте 0, чуть утоплен), середина первого — в начале
//! координат, остальные камни россыпи — вокруг на расстоянии до «разброса».

use glam::Vec3;

use super::{Built, Generator, ParamKind, ParamSpec, Rng, Values};
use crate::material_file::{Color3, MaterialEntry};
use crate::shape3d::{SPLIT_MAX_PARTS, Shape3};

/// Генератор камней.
pub struct Stone;

/// Камни россыпи: больше не бывает.
const MAX_STONES: f32 = 40.0;

const PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "порода",
        hint: "Песчаник — слоями с уступами, известняк — острыми гранями и ямками, \
               гранит — крупными округлыми глыбами",
        kind: ParamKind::Choice {
            options: &["песчаник", "известняк", "гранит"],
        },
    },
    ParamSpec {
        name: "вид",
        hint: "Валун — почти одинаковый во все стороны, плита — плоская, обломок — \
               угловатый, с большим числом сколов",
        kind: ParamKind::Choice {
            options: &["валун", "плита", "обломок"],
        },
    },
    ParamSpec {
        name: "размер",
        hint: "Длина первого (самого большого) камня",
        kind: ParamKind::Number {
            default: 1.2,
            min: 0.1,
            max: 6.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "выветривание",
        hint: "0 — свежий скол с острыми рёбрами, 1 — рёбра сильно скруглены",
        kind: ParamKind::Number {
            default: 0.35,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "обкатанность",
        hint: "Сколько камень катала вода: 0 — угловатый, 1 — гладкая галька, \
               от трещин почти ничего не осталось",
        kind: ParamKind::Number {
            default: 0.0,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "камней",
        hint: "1 — один камень; больше — россыпь вокруг первого, камни мельче",
        kind: ParamKind::Number {
            default: 1.0,
            min: 1.0,
            max: MAX_STONES,
            unit: "",
        },
    },
    ParamSpec {
        name: "разброс",
        hint: "На каком расстоянии от первого камня лежат остальные",
        kind: ParamKind::Number {
            default: 3.0,
            min: 0.5,
            max: 20.0,
            unit: "м",
        },
    },
];

/// Номера материалов: три оттенка породы.
const ROCK: u32 = 0;

/// Как порода трескается и выветривается.
struct Rock {
    /// Цвет (линейный); у GeoloJS — `lithologies` в `geology.js`.
    color: [f32; 3],
    /// Скругление тела до трещин (доля меньшей стороны).
    round: f32,
    /// Плоскостей трещин у валуна.
    cuts: usize,
    /// Насколько глубоко режут трещины: 1 — по самой поверхности тела, меньше — глубже.
    depth: f32,
    /// Слоёв (песчаник): тело — стопка коробок с уступами.
    layers: usize,
    /// Ямок растворения (известняк).
    pits: usize,
    /// Наклон трещин к горизонту: 0 — только боковые, 1 — в любую сторону.
    tilt: f32,
}

fn rock(name: &str) -> Rock {
    match name {
        "известняк" => Rock {
            color: [0.394, 0.371, 0.307],
            round: 0.12,
            cuts: 5,
            depth: 0.62,
            layers: 1,
            pits: 3,
            tilt: 0.72,
        },
        "гранит" => Rock {
            color: [0.246, 0.235, 0.213],
            round: 0.26,
            cuts: 3,
            depth: 0.7,
            layers: 1,
            pits: 0,
            tilt: 0.5,
        },
        _ => Rock {
            color: [0.301, 0.143, 0.098],
            round: 0.18,
            cuts: 3,
            depth: 0.68,
            layers: 3,
            pits: 0,
            tilt: 0.45,
        },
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

/// Случайное направление: по `tilt` от боковых (горизонтальных) к любым.
fn direction(rng: &mut Rng, tilt: f32) -> Vec3 {
    let y = rng.range(-1.0, 1.0) * tilt;
    let a = rng.range(0.0, std::f32::consts::TAU);
    let r = (1.0 - y * y).max(0.0).sqrt();
    Vec3::new(r * a.cos(), y, r * a.sin())
}

/// Один камень с размерами `size` (x, y, z), серединой в начале координат.
fn stone(
    rng: &mut Rng,
    r: &Rock,
    kind: &str,
    size: Vec3,
    weather: f32,
    carried: f32,
    material: u32,
) -> Shape3 {
    let small = size.min_element();
    // Тело: скруглённая коробка; у обкатанного — почти эллипсоид.
    let round = (r.round + 0.35 * carried + 0.2 * weather).min(0.5) * small;
    let body = if r.layers > 1 && kind != "обломок" {
        // Песчаник: слои разной ширины, сдвинутые друг от друга, — уступы и подрезы,
        // как у GeoloJS («shelf», «undercut»). Обкатка их сглаживает.
        let n = r.layers;
        let h = size.y / n as f32;
        let layers = (0..n)
            .map(|k| {
                let shrink = 1.0 - rng.range(0.0, 0.16) * (1.0 - carried);
                let shift = Vec3::new(rng.jitter(0.05), 0.0, rng.jitter(0.05)) * size;
                let y = -size.y / 2.0 + h * (k as f32 + 0.5);
                Shape3::Box {
                    size: [size.x * shrink, h * 1.02, size.z * shrink],
                    round: round.min(h * 0.5),
                }
                .at((shift + Vec3::Y * y).to_array())
            })
            .collect();
        Shape3::Union {
            shapes: layers,
            smooth: h * (0.1 + 0.5 * carried),
        }
    } else {
        // Бугры: одна-две скруглённые коробки поменьше, слитые с телом, — камень не
        // симметричный (у GeoloJS — низкие гармоники радиуса по случайным осям).
        let lumps = if kind == "плита" { 0 } else { 2 };
        let mut parts = vec![Shape3::Box {
            size: size.to_array(),
            round,
        }];
        for _ in 0..lumps {
            let k = rng.range(0.5, 0.75);
            let shift = Vec3::new(rng.jitter(0.35), rng.jitter(0.15), rng.jitter(0.35)) * size;
            let lump = size * Vec3::new(k, rng.range(0.6, 0.9), k);
            parts.push(
                Shape3::Box {
                    size: lump.to_array(),
                    round: round.min(lump.min_element() * 0.5),
                }
                .at(shift.to_array()),
            );
        }
        if parts.len() == 1 {
            parts.remove(0)
        } else {
            Shape3::Union {
                shapes: parts,
                smooth: small * 0.3,
            }
        }
    };
    // Трещины: плоскости, отрезающие от тела куски. Обкатка и выветривание оставляют
    // от них меньше (у GeoloJS — `fractureKeep`): плоскость уходит к поверхности тела.
    let keep = (1.0 - 0.45 * weather - 0.7 * carried).clamp(0.08, 1.0);
    let cuts = match kind {
        "обломок" => r.cuts + 3,
        "плита" => r.cuts + 1,
        _ => r.cuts,
    };
    let half = size * 0.5;
    let mut shapes = vec![body];
    let tilt = if kind == "обломок" {
        1.0
    } else {
        r.tilt
    };
    for _ in 0..cuts {
        let mut n = direction(rng, tilt);
        if kind == "плита" {
            // У плиты трещины почти вертикальные: верх и низ — плоскости напластования.
            n.y *= 0.2;
        }
        let n = n.normalize_or(Vec3::X);
        // Расстояние до поверхности коробки вдоль n.
        let reach = (n.abs() * half).element_sum();
        let deeper = if kind == "обломок" { 0.1 } else { 0.0 };
        let depth = r.depth - deeper + rng.range(0.0, 0.18);
        let offset = reach * (1.0 - (1.0 - depth) * keep);
        shapes.push(Shape3::Plane {
            normal: n.to_array(),
            offset,
        });
    }
    let edge = small * (0.02 + 0.22 * weather + 0.2 * carried);
    let mut shape = Shape3::Intersect {
        shapes,
        smooth: edge,
    };
    // Известняк: ямки растворения на верхней стороне.
    if r.pits > 0 && carried < 0.6 {
        let pits: Vec<Shape3> = (0..r.pits)
            .map(|_| {
                let pr = small * rng.range(0.08, 0.16);
                let at = Vec3::new(
                    rng.jitter(half.x * 0.6),
                    half.y + pr * 0.35,
                    rng.jitter(half.z * 0.6),
                );
                Shape3::Sphere { radius: pr }.at(at.to_array())
            })
            .collect();
        shape = Shape3::Subtract {
            base: Box::new(shape),
            cut: pits,
            smooth: small * 0.03,
        };
    }
    Shape3::Paint {
        material,
        shape: Box::new(shape),
    }
}

/// Пропорции камня (длина 1): у валуна — почти куб, у плиты — плоская, у обломка —
/// вытянутый.
fn proportions(rng: &mut Rng, kind: &str, carried: f32) -> Vec3 {
    let p = match kind {
        "плита" => Vec3::new(1.0, rng.range(0.16, 0.3), rng.range(0.55, 0.85)),
        "обломок" => Vec3::new(1.0, rng.range(0.45, 0.75), rng.range(0.5, 0.8)),
        _ => Vec3::new(1.0, rng.range(0.6, 0.8), rng.range(0.7, 0.95)),
    };
    // Вода катает камень плоским: галька ниже валуна.
    Vec3::new(p.x, p.y * (1.0 - 0.3 * carried), p.z)
}

impl Generator for Stone {
    fn name(&self) -> &'static str {
        "камни"
    }

    fn version(&self) -> u32 {
        1
    }

    fn params(&self) -> &'static [ParamSpec] {
        PARAMS
    }

    fn build(&self, _version: u32, seed: u64, v: &Values) -> Result<Built, String> {
        let r = rock(v.choice("порода"));
        let kind = v.choice("вид");
        let length = v.number("размер");
        let weather = v.number("выветривание");
        let carried = v.number("обкатанность");
        let count = v.number("камней").round().clamp(1.0, MAX_STONES) as usize;
        let spread = v.number("разброс");
        let root = Rng::new(seed);
        // Отдельные потоки: россыпь не меняет первый камень, форма — места камней.
        let mut form = root.split("форма");
        let mut places = root.split("места");
        let mut out: Vec<Shape3> = Vec::new();
        let mut placed: Vec<(Vec3, f32)> = Vec::new();
        for i in 0..count {
            // Первый — полного размера, остальные мельче (мелких больше).
            let scale = if i == 0 {
                1.0
            } else {
                0.2 + 0.6 * form.unit().powi(2)
            };
            let size = proportions(&mut form, kind, carried) * length * scale;
            let shade = form.pick(3) as u32;
            let yaw = form.range(0.0, 360.0);
            let lean = [form.jitter(6.0), 0.0, form.jitter(6.0)];
            let shape = stone(&mut form, &r, kind, size, weather, carried, ROCK + shade);
            // Место: первый в середине, остальные — по кругу, не налезая на прежние.
            let radius = size.x.max(size.z) * 0.5;
            let mut at = Vec3::ZERO;
            if i > 0 {
                for _ in 0..12 {
                    let a = places.range(0.0, std::f32::consts::TAU);
                    let d = spread * places.unit().sqrt();
                    at = Vec3::new(d * a.cos(), 0.0, d * a.sin());
                    if placed
                        .iter()
                        .all(|&(p, pr)| p.distance(at) > (pr + radius) * 0.8)
                    {
                        break;
                    }
                }
            }
            placed.push((at, radius));
            // Чуть утоплен в землю: так камень лежит, а не стоит на ребре.
            let sink = size.y * (0.08 + 0.1 * carried);
            out.push(Shape3::Move {
                at: (at + Vec3::Y * (size.y * 0.5 - sink)).to_array(),
                turn: [lean[0], yaw, lean[2]],
                scale: 1.0,
                shape: Box::new(shape),
            });
        }
        if out.len() > SPLIT_MAX_PARTS {
            return Err(format!("камней {} — больше {SPLIT_MAX_PARTS}", out.len()));
        }
        let shade = |k: f32| r.color.map(|c| (c * k).min(1.0));
        let materials = vec![
            material("камень", r.color),
            material("камень тёмный", shade(0.82)),
            material("камень светлый", shade(1.15)),
        ];
        Ok(Built {
            shape: Shape3::Union {
                shapes: out,
                smooth: 0.0,
            },
            materials,
            meshes: Vec::new(),
            shadows: Vec::new(),
            sockets: Default::default(),
        })
    }
}
