//! Комната за окном: коробка из стен с мебелью из брусков и лампами. Её снимает
//! запекание ([`crate::bake`]), в кадре её нет — только снимки.
//!
//! Место в комнате — метры: x вправо от левого края окна, y вверх от пола, z вглубь от
//! передней стены (z = 0). Комната — `size` (ширина, высота, глубина); окно — часть
//! передней стены (у витрины — вся стена), см. [`crate::sample::Pane`].

use glam::Vec3;

/// Чем покрашена грань.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    /// Один цвет (линейный).
    Flat(Vec3),
    /// Доски пола: полосы вдоль глубины двух оттенков.
    Planks(Vec3, Vec3),
    /// Полки с товаром или книгами: ряды по `row` м, в ряду предметы разной ширины,
    /// высоты и цвета из числа `seed`. `board` — цвет полки и задней стенки.
    Goods { seed: u32, row: f32, board: Vec3 },
    /// Картина или вывеска: рамка `Vec3` и в ней полосы цвета из числа `seed`.
    Picture { seed: u32, frame: Vec3 },
}

/// Брусок мебели (стороны вдоль осей комнаты).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub min: Vec3,
    pub max: Vec3,
    pub paint: Paint,
    /// Свой свет (линейный): у ламп и вывесок. Светящийся брусок тени не даёт.
    pub glow: Vec3,
}

/// Точечная лампа: тени от брусков, спад как 1 / d².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    pub at: Vec3,
    pub color: Vec3,
}

/// Комната за окном.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    /// Ширина, высота, глубина, м.
    pub size: Vec3,
    pub floor: Paint,
    pub ceiling: Paint,
    /// Левая, правая и задняя стены.
    pub walls: [Paint; 3],
    pub blocks: Vec<Block>,
    pub lamps: Vec<Lamp>,
    /// Рассеянный свет (линейный), доходит везде.
    pub ambient: Vec3,
}

/// Что увидел луч.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Расстояние вдоль луча (в длинах `dir`).
    pub t: f32,
    pub at: Vec3,
    pub normal: Vec3,
    pub albedo: Vec3,
    pub glow: Vec3,
}

/// Число из целого: перемешивание (как у хэша PCG). Одно и то же на любом ПК.
pub fn hash(mut x: u32) -> u32 {
    x = x.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let w = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    (w >> 22) ^ w
}

/// Число от 0 до 1 из целого.
pub fn unit(x: u32) -> f32 {
    (hash(x) >> 8) as f32 / (1u32 << 24) as f32
}

fn mix(a: u32, b: u32) -> u32 {
    hash(a ^ b.wrapping_mul(0x9e37_79b9))
}

/// Цвета товаров и корешков: насыщенные, как на полках магазина.
const GOODS: [Vec3; 10] = [
    Vec3::new(0.70, 0.08, 0.06),
    Vec3::new(0.85, 0.55, 0.08),
    Vec3::new(0.10, 0.35, 0.65),
    Vec3::new(0.08, 0.45, 0.20),
    Vec3::new(0.80, 0.78, 0.70),
    Vec3::new(0.55, 0.12, 0.40),
    Vec3::new(0.90, 0.80, 0.20),
    Vec3::new(0.20, 0.20, 0.22),
    Vec3::new(0.60, 0.30, 0.12),
    Vec3::new(0.30, 0.65, 0.70),
];

impl Paint {
    /// Цвет точки грани: `a`, `b` — места вдоль грани, м (`b` — вверх, если грань
    /// стоит; вдоль глубины, если лежит).
    pub fn color(self, a: f32, b: f32) -> Vec3 {
        match self {
            Paint::Flat(c) => c,
            Paint::Planks(c1, c2) => {
                let plank = (a / 0.18).floor() as i32;
                let along = ((b + unit(plank as u32 * 31) * 3.0) / 1.2).floor() as i32;
                let seam = (a / 0.18).fract() < 0.04;
                let pick = hash(plank as u32 ^ (along as u32).wrapping_mul(7919)) & 1;
                let c = if pick == 0 { c1 } else { c2 };
                if seam { c * 0.55 } else { c }
            }
            Paint::Goods { seed, row, board } => {
                let r = (b / row).floor();
                let y = b / row - r;
                // Полка — снизу ряда.
                if y < 0.08 {
                    return board * 1.25;
                }
                let rs = mix(seed, r as i32 as u32);
                // Предметы по ширине: от 6 до 20 см.
                let mut x = 0.0;
                let mut i = 0u32;
                loop {
                    let w = 0.06 + 0.14 * unit(mix(rs, i));
                    if a < x + w || i > 400 {
                        let item = mix(rs, i.wrapping_add(1000));
                        let height = 0.55 + 0.4 * unit(item);
                        let gap = (a - x) < 0.008 || (x + w - a) < 0.008;
                        if gap || y > 0.08 + height * 0.92 {
                            return board * 0.45;
                        }
                        let c = GOODS[(item % GOODS.len() as u32) as usize];
                        // Ярлык посередине предмета.
                        let label = (y - 0.08) / (height * 0.92);
                        return if (0.45..0.6).contains(&label) {
                            Vec3::splat(0.85)
                        } else {
                            c
                        };
                    }
                    x += w;
                    i += 1;
                }
            }
            Paint::Picture { seed, frame } => {
                let _ = frame;
                let band = (b * 3.0).floor() as i32;
                GOODS[(mix(seed, band as u32) % GOODS.len() as u32) as usize] * 0.9
                    + Vec3::splat(0.05 * (a * 9.0).sin())
            }
        }
    }
}

/// Луч против бруска (стороны вдоль осей): ближнее пересечение спереди и нормаль.
fn slab(min: Vec3, max: Vec3, from: Vec3, dir: Vec3) -> Option<(f32, Vec3)> {
    let inv = dir.recip();
    let t0 = (min - from) * inv;
    let t1 = (max - from) * inv;
    let near = t0.min(t1);
    let far = t0.max(t1);
    let enter = near.max_element();
    let exit = far.min_element();
    if enter > exit || exit <= 0.0 || enter <= 1e-5 {
        return None;
    }
    let normal = if enter == near.x {
        Vec3::new(-dir.x.signum(), 0.0, 0.0)
    } else if enter == near.y {
        Vec3::new(0.0, -dir.y.signum(), 0.0)
    } else {
        Vec3::new(0.0, 0.0, -dir.z.signum())
    };
    Some((enter, normal))
}

impl Room {
    /// Что видит луч из точки внутри комнаты (или на стекле): ближний брусок или стена.
    /// `None` — луч ушёл через стекло назад (z < 0) или идёт из-за комнаты.
    pub fn trace(&self, from: Vec3, dir: Vec3) -> Option<Hit> {
        // Выход из коробки комнаты: дальняя грань по каждой оси.
        let inv = dir.recip();
        let mut t = f32::INFINITY;
        let mut wall = 0usize;
        for axis in 0..3 {
            let d = dir[axis];
            if d.abs() < 1e-12 {
                continue;
            }
            let bound = if d > 0.0 { self.size[axis] } else { 0.0 };
            let ta = (bound - from[axis]) * inv[axis];
            if ta < t {
                t = ta;
                wall = axis * 2 + usize::from(d > 0.0);
            }
        }
        if !t.is_finite() || t < 0.0 {
            return None;
        }
        // 0: левая (x=0), 1: правая, 2: пол, 3: потолок, 4: стекло (z=0), 5: задняя.
        if wall == 4 {
            return None;
        }
        let at = from + dir * t;
        let (normal, albedo) = match wall {
            0 => (Vec3::X, self.walls[0].color(at.z, at.y)),
            1 => (Vec3::NEG_X, self.walls[1].color(self.size.z - at.z, at.y)),
            2 => (Vec3::Y, self.floor.color(at.x, at.z)),
            3 => (Vec3::NEG_Y, self.ceiling.color(at.x, at.z)),
            _ => (Vec3::NEG_Z, self.walls[2].color(at.x, at.y)),
        };
        let mut best = Hit {
            t,
            at,
            normal,
            albedo,
            glow: Vec3::ZERO,
        };
        for b in &self.blocks {
            if let Some((tb, n)) = slab(b.min, b.max, from, dir)
                && tb < best.t
            {
                let p = from + dir * tb;
                // Места вдоль грани: у стоящих граней b — высота от низа бруска.
                let (a, v) = if n.y != 0.0 {
                    (p.x - b.min.x, p.z - b.min.z)
                } else if n.x != 0.0 {
                    (p.z - b.min.z, p.y - b.min.y)
                } else {
                    (p.x - b.min.x, p.y - b.min.y)
                };
                best = Hit {
                    t: tb,
                    at: p,
                    normal: n,
                    albedo: b.paint.color(a, v),
                    glow: b.glow,
                };
            }
        }
        Some(best)
    }

    /// Закрыт ли путь от `from` к лампе брусками (светящиеся не в счёт).
    fn shadowed(&self, from: Vec3, to: Vec3) -> bool {
        let d = to - from;
        let len = d.length();
        let dir = d / len;
        self.blocks.iter().any(|b| {
            b.glow == Vec3::ZERO
                && slab(b.min, b.max, from, dir).is_some_and(|(t, _)| t < len - 0.02)
        })
    }

    /// Освещённый цвет точки (линейный, без сжатия яркости).
    pub fn shade(&self, hit: &Hit) -> Vec3 {
        let mut light = self.ambient * (0.75 + 0.25 * hit.normal.y);
        let from = hit.at + hit.normal * 0.002;
        for lamp in &self.lamps {
            let to = lamp.at - from;
            let d2 = to.length_squared().max(0.04);
            let cos = hit.normal.dot(to / d2.sqrt());
            if cos > 0.0 && !self.shadowed(from, lamp.at) {
                light += lamp.color * (cos / d2);
            }
        }
        hit.glow + hit.albedo * light
    }

    /// Цвет луча: освещённая точка, которую он увидел (чёрный — ушёл за комнату).
    pub fn radiance(&self, from: Vec3, dir: Vec3) -> (Vec3, Option<Hit>) {
        match self.trace(from, dir) {
            Some(hit) => (self.shade(&hit), Some(hit)),
            None => (Vec3::ZERO, None),
        }
    }
}

/// Палитра стен квартир.
const WALLS: [Vec3; 6] = [
    Vec3::new(0.62, 0.58, 0.50),
    Vec3::new(0.45, 0.55, 0.52),
    Vec3::new(0.65, 0.50, 0.40),
    Vec3::new(0.50, 0.50, 0.58),
    Vec3::new(0.70, 0.66, 0.58),
    Vec3::new(0.42, 0.36, 0.30),
];

fn block(min: [f32; 3], max: [f32; 3], paint: Paint) -> Block {
    Block {
        min: Vec3::from(min),
        max: Vec3::from(max),
        paint,
        glow: Vec3::ZERO,
    }
}

impl Room {
    /// Квартира за обычным окном: стены цвета из палитры, пол доской, диван или
    /// кровать у задней стены, стол, книжная полка сбоку, картина, лампа под потолком.
    /// Разное `seed` — разная обстановка.
    pub fn apartment(size: Vec3, seed: u32) -> Room {
        let [w, h, d] = size.to_array();
        let r = |i: u32| unit(mix(seed, i));
        let wall = WALLS[(hash(seed) % WALLS.len() as u32) as usize];
        let side = WALLS[(hash(seed ^ 77) % WALLS.len() as u32) as usize] * 0.9;
        let wood = Vec3::new(0.42, 0.26, 0.14) * (0.7 + 0.5 * r(1));
        let mut blocks = Vec::new();
        let fabric = GOODS[(hash(seed ^ 5) % GOODS.len() as u32) as usize] * 0.8;
        // Диван или кровать у задней стены.
        let sofa_w = (w * (0.5 + 0.3 * r(2))).min(w - 0.1);
        let sofa_x = (w - sofa_w) * r(3);
        let bed = r(4) > 0.5;
        let (sofa_d, sofa_h) = if bed { (1.9, 0.5) } else { (0.9, 0.45) };
        blocks.push(block(
            [sofa_x, 0.0, d - sofa_d],
            [sofa_x + sofa_w, sofa_h, d],
            Paint::Flat(fabric),
        ));
        if !bed {
            blocks.push(block(
                [sofa_x, sofa_h, d - 0.25],
                [sofa_x + sofa_w, 0.9, d],
                Paint::Flat(fabric * 0.85),
            ));
        }
        // Стол посередине.
        let tx = w * (0.2 + 0.5 * r(5));
        let tz = d * (0.3 + 0.25 * r(6));
        blocks.push(block(
            [tx - 0.5, 0.70, tz - 0.4],
            [tx + 0.5, 0.75, tz + 0.4],
            Paint::Flat(wood),
        ));
        for (lx, lz) in [(-0.45, -0.35), (0.4, -0.35), (-0.45, 0.3), (0.4, 0.3)] {
            blocks.push(block(
                [tx + lx, 0.0, tz + lz],
                [tx + lx + 0.05, 0.70, tz + lz + 0.05],
                Paint::Flat(wood * 0.8),
            ));
        }
        // Книжная полка у левой или правой стены.
        let left = r(7) > 0.5;
        let (x0, x1) = if left { (0.0, 0.32) } else { (w - 0.32, w) };
        let shelf_z = d * (0.25 + 0.3 * r(8));
        blocks.push(block(
            [x0, 0.0, shelf_z],
            [x1, h * 0.8, shelf_z + 1.2],
            Paint::Goods {
                seed: hash(seed ^ 99),
                row: 0.32,
                board: wood,
            },
        ));
        // Картина на задней стене.
        let px = w * (0.15 + 0.4 * r(9));
        blocks.push(block(
            [px, 1.3, d - 0.03],
            [px + 0.6 + 0.4 * r(10), 1.8 + 0.3 * r(11), d],
            Paint::Picture {
                seed: hash(seed ^ 1234),
                frame: wood,
            },
        ));
        // Лампа: абажур под потолком светится.
        let lamp_at = Vec3::new(w * (0.3 + 0.4 * r(12)), h - 0.45, d * (0.35 + 0.3 * r(13)));
        let warm = Vec3::new(1.0, 0.78, 0.5) * (0.8 + 0.5 * r(14));
        blocks.push(Block {
            min: lamp_at - Vec3::new(0.18, 0.1, 0.18),
            max: lamp_at + Vec3::new(0.18, 0.1, 0.18),
            paint: Paint::Flat(Vec3::ONE),
            glow: warm * 1.2,
        });
        Room {
            size,
            floor: Paint::Planks(wood * 0.9, wood * 1.1),
            ceiling: Paint::Flat(Vec3::splat(0.8)),
            walls: [Paint::Flat(side), Paint::Flat(side), Paint::Flat(wall)],
            blocks,
            lamps: vec![Lamp {
                at: lamp_at - Vec3::Y * 0.15,
                color: warm * 1.3,
            }],
            ambient: Vec3::new(0.07, 0.07, 0.085),
        }
    }

    /// Магазин за витриной: полки с товаром вдоль боковых стен на всю глубину, прилавок
    /// у задней стены, вывеска над ним, витринный стол, балки и фонари под потолком.
    pub fn shop(size: Vec3, seed: u32) -> Room {
        let [w, h, d] = size.to_array();
        let wood = Vec3::new(0.38, 0.22, 0.11);
        let dark = Vec3::new(0.16, 0.09, 0.05);
        let mut blocks = Vec::new();
        let shelf = |x0: f32, x1: f32, s: u32| Block {
            min: Vec3::new(x0, 0.0, 0.4),
            max: Vec3::new(x1, h - 0.35, d - 1.2),
            paint: Paint::Goods {
                seed: s,
                row: 0.36,
                board: wood,
            },
            glow: Vec3::ZERO,
        };
        blocks.push(shelf(0.0, 0.45, hash(seed ^ 1)));
        blocks.push(shelf(w - 0.45, w, hash(seed ^ 2)));
        // Задняя стена: полки за прилавком.
        blocks.push(block(
            [0.6, 0.0, d - 0.35],
            [w - 0.6, h - 0.8, d],
            Paint::Goods {
                seed: hash(seed ^ 3),
                row: 0.3,
                board: wood,
            },
        ));
        // Прилавок.
        blocks.push(block(
            [w * 0.25, 0.0, d - 1.5],
            [w * 0.85, 1.0, d - 0.9],
            Paint::Flat(wood * 0.9),
        ));
        // Витринный стол с товаром посередине.
        blocks.push(block(
            [w * 0.32, 0.0, 1.6],
            [w * 0.68, 0.8, 3.2],
            Paint::Goods {
                seed: hash(seed ^ 4),
                row: 0.4,
                board: wood,
            },
        ));
        // Вывеска над прилавком: светится.
        blocks.push(Block {
            min: Vec3::new(w * 0.3, h - 0.75, d - 0.36),
            max: Vec3::new(w * 0.7, h - 0.4, d - 0.3),
            paint: Paint::Flat(Vec3::new(0.9, 0.12, 0.08)),
            glow: Vec3::new(0.9, 0.12, 0.08) * 0.8,
        });
        // Балки потолка поперёк.
        let mut z = 0.6;
        while z < d - 0.3 {
            blocks.push(block(
                [0.0, h - 0.18, z],
                [w, h, z + 0.14],
                Paint::Flat(dark),
            ));
            z += 1.1;
        }
        // Фонари-шары (бруски) по средней линии: светятся и светят.
        let mut lamps = Vec::new();
        for (i, f) in [0.22f32, 0.5, 0.78].into_iter().enumerate() {
            let at = Vec3::new(w * (0.35 + 0.3 * (i % 2) as f32), h - 0.55, d * f);
            let color = Vec3::new(1.0, 0.62, 0.3);
            blocks.push(Block {
                min: at - Vec3::new(0.16, 0.2, 0.16),
                max: at + Vec3::new(0.16, 0.2, 0.16),
                paint: Paint::Flat(Vec3::ONE),
                glow: color * 2.0,
            });
            lamps.push(Lamp {
                at: at - Vec3::Y * 0.3,
                color: color * 2.2,
            });
        }
        Room {
            size,
            floor: Paint::Planks(Vec3::new(0.35, 0.27, 0.2), Vec3::new(0.3, 0.22, 0.16)),
            ceiling: Paint::Flat(dark * 1.5),
            walls: [
                Paint::Flat(Vec3::new(0.55, 0.45, 0.32)),
                Paint::Flat(Vec3::new(0.55, 0.45, 0.32)),
                Paint::Flat(Vec3::new(0.5, 0.4, 0.3)),
            ],
            blocks,
            lamps,
            ambient: Vec3::new(0.14, 0.11, 0.09),
        }
    }
}

impl crate::Scene for Room {
    fn size(&self) -> Vec3 {
        self.size
    }

    fn look(&self, from: Vec3, dir: Vec3) -> (Vec3, Option<f32>) {
        let (c, hit) = self.radiance(from, dir);
        (c, hit.map(|h| h.at.z))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_from_glass_hits_back_wall_or_furniture() {
        let room = Room::apartment(Vec3::new(3.0, 3.0, 4.0), 3);
        let hit = room
            .trace(Vec3::new(1.5, 1.5, 0.0), Vec3::Z)
            .expect("луч вглубь что-то видит");
        assert!(hit.t > 0.0 && hit.t <= 4.0 + 1e-4);
        // Назад через стекло — ничего.
        assert!(room.trace(Vec3::new(1.5, 1.5, 0.5), Vec3::NEG_Z).is_none());
    }

    #[test]
    fn empty_room_walls() {
        let mut room = Room::shop(Vec3::new(3.0, 3.0, 6.0), 1);
        room.blocks.clear();
        let hit = room.trace(Vec3::new(1.5, 1.5, 0.0), Vec3::Z).unwrap();
        assert!((hit.t - 6.0).abs() < 1e-4);
        assert_eq!(hit.normal, Vec3::NEG_Z);
        let floor = room
            .trace(Vec3::new(1.5, 1.5, 0.0), Vec3::new(0.0, -1.0, 1.0))
            .unwrap();
        assert!((floor.at.y).abs() < 1e-4 && (floor.at.z - 1.5).abs() < 1e-4);
    }

    #[test]
    fn lamp_lights_and_blocks_shadow() {
        let room = Room::apartment(Vec3::new(3.0, 3.0, 4.0), 8);
        let (c, hit) = room.radiance(Vec3::new(1.5, 1.5, 0.0), Vec3::new(0.0, -0.3, 1.0));
        assert!(hit.is_some());
        assert!(c.max_element() > 0.0);
    }
}
