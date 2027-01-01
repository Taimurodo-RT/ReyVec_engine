//! Генератор «забор» (Фб.1): первый и самый простой генератор, на котором проверена вся
//! цепочка рецепта — ручки, число случайности, условие («калитка»), выбор («краска»),
//! повтор деталей с разбросом.
//!
//! Забор стоит вдоль X от 0 до `длина`, низ на высоте 0, лицевая сторона смотрит на +Z.
//! Столбы через каждые 2 м (и по краям), две поперечины сзади, штакетник спереди. Износ
//! наклоняет и укорачивает доски, у старого забора часть досок выпала.

use super::{Built, Generator, ParamKind, ParamSpec, Rng, Values};
use crate::material_file::{Color3, MaterialEntry};
use crate::shape3d::{SPLIT_MAX_PARTS, Shape3};

/// Генератор забора.
pub struct Fence;

/// Столбы стоят не реже, м.
const POST_EVERY: f32 = 2.0;
/// Ширина калитки, м.
const GATE: f32 = 1.0;

const PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "длина",
        hint: "Длина забора вдоль X",
        kind: ParamKind::Number {
            default: 4.0,
            min: 1.0,
            max: 12.0,
            unit: "м",
        },
    },
    ParamSpec {
        name: "высота",
        hint: "Высота досок",
        kind: ParamKind::Number {
            default: 1.1,
            min: 0.4,
            max: 2.5,
            unit: "м",
        },
    },
    ParamSpec {
        name: "шаг",
        hint: "Расстояние между серединами соседних досок",
        kind: ParamKind::Number {
            default: 0.16,
            min: 0.08,
            max: 0.5,
            unit: "м",
        },
    },
    ParamSpec {
        name: "доска",
        hint: "Ширина доски; шире шага не бывает",
        kind: ParamKind::Number {
            default: 0.1,
            min: 0.04,
            max: 0.3,
            unit: "м",
        },
    },
    ParamSpec {
        name: "износ",
        hint: "0 — новый ровный забор, 1 — старый: доски вкривь, часть выпала",
        kind: ParamKind::Number {
            default: 0.3,
            min: 0.0,
            max: 1.0,
            unit: "",
        },
    },
    ParamSpec {
        name: "калитка",
        hint: "Проём с калиткой посередине",
        kind: ParamKind::Flag { default: false },
    },
    ParamSpec {
        name: "краска",
        hint: "Цвет досок",
        kind: ParamKind::Choice {
            options: &["дерево", "зелёная", "белая", "красная"],
        },
    },
];

/// Номера материалов забора.
const POSTS: u32 = 0;
const RAILS: u32 = 1;
/// Доски — три оттенка, с номера 2.
const BOARDS: u32 = 2;

fn paint_colors(paint: &str) -> [[f32; 3]; 3] {
    // Линейные цвета: базовый и два соседних оттенка.
    let base = match paint {
        "зелёная" => [0.10, 0.22, 0.10],
        "белая" => [0.72, 0.72, 0.68],
        "красная" => [0.38, 0.07, 0.05],
        _ => [0.33, 0.20, 0.10],
    };
    let shade = |k: f32| base.map(|c| (c * k).min(1.0));
    [base, shade(0.85), shade(1.12)]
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

fn place(at: [f32; 3], turn: [f32; 3], material: u32, shape: Shape3) -> Shape3 {
    Shape3::Move {
        at,
        turn,
        scale: 1.0,
        shape: Box::new(Shape3::Paint {
            material,
            shape: Box::new(shape),
        }),
    }
}

impl Generator for Fence {
    fn name(&self) -> &'static str {
        "забор"
    }

    fn version(&self) -> u32 {
        1
    }

    fn params(&self) -> &'static [ParamSpec] {
        PARAMS
    }

    fn build(&self, _version: u32, seed: u64, v: &Values) -> Result<Built, String> {
        let length = v.number("длина");
        let height = v.number("высота");
        let pitch = v.number("шаг");
        let board = v.number("доска");
        let wear = v.number("износ");
        let gate = v.flag("калитка");
        if board >= pitch {
            return Err(format!(
                "доска {board} м не уже шага {pitch} м: доски налезут друг на друга"
            ));
        }
        if gate && length < GATE + 2.0 * pitch {
            return Err(format!("калитке нужно {GATE} м, а забор длиной {length} м"));
        }
        let rng = Rng::new(seed);
        let mut parts = Vec::new();

        // Столбы: по краям, через POST_EVERY и по бокам калитки.
        let middle = length / 2.0;
        let mut posts: Vec<f32> = Vec::new();
        let spans = (length / POST_EVERY).ceil().max(1.0) as usize;
        for i in 0..=spans {
            posts.push(length * i as f32 / spans as f32);
        }
        if gate {
            posts.retain(|x| (x - middle).abs() > GATE / 2.0 + 0.1);
            posts.push(middle - GATE / 2.0);
            posts.push(middle + GATE / 2.0);
        }
        posts.sort_by(f32::total_cmp);
        let mut post_rng = rng.split("столбы");
        let post_h = height + 0.08;
        for &x in &posts {
            let lean = post_rng.jitter(3.0 * wear);
            parts.push(place(
                [x, post_h / 2.0, -0.05],
                [post_rng.jitter(2.0 * wear), 0.0, lean],
                POSTS,
                Shape3::Box {
                    size: [0.09, post_h, 0.09],
                    round: 0.008,
                },
            ));
        }

        // Поперечины: сзади досок, на четверти и трёх четвертях высоты. У калитки —
        // разрыв.
        let rails: Vec<(f32, f32)> = if gate {
            vec![(0.0, middle - GATE / 2.0), (middle + GATE / 2.0, length)]
        } else {
            vec![(0.0, length)]
        };
        for &(a, b) in &rails {
            for y in [0.25, 0.75] {
                parts.push(place(
                    [(a + b) / 2.0, height * y, -0.025],
                    [0.0, 0.0, 0.0],
                    RAILS,
                    Shape3::Box {
                        size: [b - a, 0.07, 0.03],
                        round: 0.005,
                    },
                ));
            }
        }

        // Доски. Калитка — те же доски в проёме, сдвинутые на 2 см вперёд, и косая
        // перекладина.
        let count = (length / pitch).floor() as usize;
        let mut board_rng = rng.split("доски");
        let mut boards = 0;
        for i in 0..count {
            let x = (i as f32 + 0.5) * length / count as f32;
            let in_gate = gate && (x - middle).abs() < GATE / 2.0 - board / 2.0;
            let on_post_gap = gate && !in_gate && (x - middle).abs() < GATE / 2.0 + board / 2.0;
            // Числа берутся всегда, даже для выпавшей доски: тогда соседние доски не
            // меняются, когда меняется износ.
            let missing = board_rng.chance(0.15 * wear * wear);
            let shorter = board_rng.range(0.0, 0.12 * wear);
            let lean = board_rng.jitter(4.0 * wear);
            let twist = board_rng.jitter(3.0 * wear);
            let shade = board_rng.pick(3) as u32;
            if on_post_gap || (missing && !in_gate) {
                continue;
            }
            let h = height * (1.0 - shorter);
            let z = if in_gate { 0.04 } else { 0.0 };
            parts.push(place(
                [x, h / 2.0 + 0.03, z],
                [0.0, twist, lean],
                BOARDS + shade,
                Shape3::Box {
                    size: [board, h, 0.02],
                    round: 0.004,
                },
            ));
            boards += 1;
        }
        if gate {
            let diag = (GATE * GATE + (height * 0.5).powi(2)).sqrt();
            let angle = (height * 0.5 / GATE).atan().to_degrees();
            parts.push(place(
                [middle, height * 0.5, 0.06],
                [0.0, 0.0, angle],
                RAILS,
                Shape3::Box {
                    size: [diag, 0.06, 0.025],
                    round: 0.005,
                },
            ));
        }
        if parts.len() > SPLIT_MAX_PARTS {
            return Err(format!(
                "деталей выходит {} ({boards} досок), а можно до {SPLIT_MAX_PARTS}: \
                 увеличьте шаг или уменьшите длину",
                parts.len()
            ));
        }

        let [c0, c1, c2] = paint_colors(v.choice("краска"));
        let materials = vec![
            material("столбы", [0.20, 0.13, 0.07]),
            material("поперечины", [0.26, 0.16, 0.08]),
            material("доски", c0),
            material("доски тёмные", c1),
            material("доски светлые", c2),
        ];
        Ok(Built {
            shape: Shape3::Union {
                shapes: parts,
                smooth: 0.0,
            },
            materials,
            meshes: Vec::new(),
            shadows: Vec::new(),
            sockets: Default::default(),
        })
    }
}
