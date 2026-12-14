//! Разреженные кирпичи модели 8³ (IsoClay, этап С.0в, `docs/roadmap/isoclay.md`): эталон
//! на процессоре для будущего кэша кирпичей вьюпорта и замеры, которые решают, нужен ли
//! этот кэш.
//!
//! Пространство модели делится на кирпичи по 8×8×8 точек с шагом `voxel`; соседние
//! кирпичи делят грань, поэтому кирпич покрывает 7 клеток по стороне, и трилинейная
//! выборка внутри кирпича не читает соседа. Кирпич заводится только у поверхности: если
//! расстояние в его середине по модулю не больше половины диагонали плюс полоса.
//! Расстояние хранится одним байтом в полосе `±band` ([`encode`]).
//!
//! Модель считается деталями ([`compile_parts`]): у каждого кирпича короткий список
//! деталей, чья коробка не дальше половины диагонали и полосы, — тот же список, который
//! получит compute-шейдер пересчёта. Для жёсткого объединения деталей наименьшее из
//! расстояний деталей списка — точное расстояние модели в полосе.

use std::collections::HashSet;

use glam::{IVec3, Vec3};

use crate::Camera3D;
use crate::shape3d::{CompileError, Program, Shape3, compile_parts};

/// Точек по стороне кирпича.
pub const BRICK: i32 = 8;
/// Клеток по стороне кирпича (соседи делят грань).
pub const CELLS: i32 = BRICK - 1;
/// Полоса хранимого расстояния, в шагах решётки.
pub const BAND_VOXELS: f32 = 2.0;

/// Полоса при шаге `voxel`.
pub fn band(voxel: f32) -> f32 {
    BAND_VOXELS * voxel
}

/// Расстояние → байт: −band → 0, 0 → 127,5, +band → 255 (дальше — край полосы).
pub fn encode(d: f32, band: f32) -> u8 {
    let t = (d / band).clamp(-1.0, 1.0) * 0.5 + 0.5;
    (t * 255.0).round() as u8
}

/// Байт → расстояние (обратное [`encode`]); ошибка не больше `band / 255`.
pub fn decode(v: u8, band: f32) -> f32 {
    (f32::from(v) / 255.0 * 2.0 - 1.0) * band
}

/// Решётка кирпичей вокруг коробки модели.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrickGrid {
    pub voxel: f32,
    /// Первая точка первого кирпича.
    pub origin: Vec3,
    /// Кирпичей по осям.
    pub dims: IVec3,
}

impl BrickGrid {
    /// Решётка, покрывающая коробку `lo..hi` с запасом в полосу.
    pub fn covering(lo: Vec3, hi: Vec3, voxel: f32) -> Self {
        let pad = band(voxel) + voxel;
        let origin = lo - Vec3::splat(pad);
        let side = CELLS as f32 * voxel;
        let size = hi + Vec3::splat(pad) - origin;
        let dims = (size / side).ceil().as_ivec3().max(IVec3::ONE);
        Self {
            voxel,
            origin,
            dims,
        }
    }

    /// Сторона кирпича, м.
    pub fn side(&self) -> f32 {
        CELLS as f32 * self.voxel
    }

    /// Коробка кирпича `b`.
    pub fn brick_box(&self, b: IVec3) -> (Vec3, Vec3) {
        let lo = self.origin + b.as_vec3() * self.side();
        (lo, lo + Vec3::splat(self.side()))
    }

    /// Номера кирпичей, задевающих коробку `lo..hi` (в пределах решётки).
    pub fn bricks_in(&self, lo: Vec3, hi: Vec3) -> impl Iterator<Item = IVec3> {
        let side = self.side();
        let a = ((lo - self.origin) / side)
            .floor()
            .as_ivec3()
            .max(IVec3::ZERO);
        let b = ((hi - self.origin) / side)
            .floor()
            .as_ivec3()
            .min(self.dims - IVec3::ONE);
        (a.z..=b.z).flat_map(move |z| {
            (a.y..=b.y).flat_map(move |y| (a.x..=b.x).map(move |x| IVec3::new(x, y, z)))
        })
    }

    /// Всего кирпичей в решётке.
    pub fn count(&self) -> usize {
        (self.dims.x * self.dims.y * self.dims.z) as usize
    }
}

/// Расстояние между коробками (0, если пересекаются).
fn boxes_distance(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> f32 {
    (b.0 - a.1).max(a.0 - b.1).max(Vec3::ZERO).length()
}

/// Модель, собранная деталями, с коробками деталей.
pub struct ModelParts {
    pub parts: Vec<Program>,
    /// Коробка детали; `None` — деталь бесконечна (её считают везде).
    boxes: Vec<Option<(Vec3, Vec3)>>,
}

impl ModelParts {
    pub fn new(shape: &Shape3) -> Result<Self, CompileError> {
        let parts = compile_parts(shape)?;
        let boxes = parts.iter().map(|p| p.bounds_box).collect();
        Ok(Self { parts, boxes })
    }

    /// Детали, которые могут дать расстояние ближе `reach` где-то в коробке `lo..hi`.
    pub fn list(&self, lo: Vec3, hi: Vec3, reach: f32) -> Vec<u32> {
        self.boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.is_none_or(|b| boxes_distance(b, (lo, hi)) <= reach))
            .map(|(n, _)| n as u32)
            .collect()
    }

    /// Расстояние в точке по списку деталей; пустой список — «не ближе `far`».
    pub fn distance(&self, list: &[u32], p: Vec3, far: f32) -> f32 {
        list.iter()
            .map(|&n| self.parts[n as usize].distance(p).0)
            .fold(far, f32::min)
    }
}

/// Кирпич поверхности: номер в решётке и список деталей рядом.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceBrick {
    pub at: IVec3,
    pub list: Vec<u32>,
}

/// Кирпичи у поверхности модели.
pub fn surface_bricks(model: &ModelParts, grid: &BrickGrid) -> Vec<SurfaceBrick> {
    let band = band(grid.voxel);
    let half_diag = grid.side() * 0.5 * 3f32.sqrt();
    let reach = half_diag * 2.0 + band;
    let mut out = Vec::new();
    for z in 0..grid.dims.z {
        for y in 0..grid.dims.y {
            for x in 0..grid.dims.x {
                let at = IVec3::new(x, y, z);
                let (lo, hi) = grid.brick_box(at);
                let list = model.list(lo, hi, band);
                if list.is_empty() {
                    continue;
                }
                let center = (lo + hi) * 0.5;
                // Список для середины — с запасом на полдиагонали: деталь дальше от
                // коробки кирпича, чем полоса, в нём ничего не меняет.
                let wide = model.list(lo, hi, reach);
                let d = model.distance(&wide, center, f32::MAX);
                if d.abs() <= half_diag + band {
                    out.push(SurfaceBrick { at, list });
                }
            }
        }
    }
    out
}

/// Числа кирпича: 8³ байт, X быстрее всего, потом Y, потом Z.
pub fn bake_brick(model: &ModelParts, grid: &BrickGrid, brick: &SurfaceBrick) -> Vec<u8> {
    let band = band(grid.voxel);
    let (lo, _) = grid.brick_box(brick.at);
    let mut out = Vec::with_capacity((BRICK * BRICK * BRICK) as usize);
    for k in 0..BRICK {
        for j in 0..BRICK {
            for i in 0..BRICK {
                let p = lo + IVec3::new(i, j, k).as_vec3() * grid.voxel;
                out.push(encode(model.distance(&brick.list, p, band), band));
            }
        }
    }
    out
}

/// Трилинейная выборка кирпича в точке `p` внутри его коробки.
pub fn sample_brick(values: &[u8], grid: &BrickGrid, at: IVec3, p: Vec3) -> f32 {
    let band = band(grid.voxel);
    let (lo, _) = grid.brick_box(at);
    let t = ((p - lo) / grid.voxel).clamp(Vec3::ZERO, Vec3::splat(CELLS as f32 - 1e-4));
    let c = t.floor().as_ivec3();
    let f = t - c.as_vec3();
    let v = |i: i32, j: i32, k: i32| {
        let q = c + IVec3::new(i, j, k);
        decode(values[(q.x + BRICK * (q.y + BRICK * q.z)) as usize], band)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = lerp(v(0, 0, 0), v(1, 0, 0), f.x);
    let x10 = lerp(v(0, 1, 0), v(1, 1, 0), f.x);
    let x01 = lerp(v(0, 0, 1), v(1, 0, 1), f.x);
    let x11 = lerp(v(0, 1, 1), v(1, 1, 1), f.x);
    lerp(lerp(x00, x10, f.y), lerp(x01, x11, f.y), f.z)
}

/// Обёртка вокруг правки: сдвиг, зеркало или повтор родителя.
#[derive(Clone)]
enum Wrap {
    Move([f32; 3], [f32; 3], f32),
    Mirror(crate::shape3d::Axis),
    Repeat(u32, [f32; 3]),
}

/// Коробки влияния правок (примитивов) модели в её осях: коробка самого примитива на его
/// месте (с копиями зеркала и повтора), расширенная на все плавные швы, через которые он
/// смешивается с соседями. Правка внутри этой коробки — всё, что меняет поле.
pub fn edit_boxes(shape: &Shape3) -> Vec<(Vec3, Vec3)> {
    fn walk(s: &Shape3, wraps: &mut Vec<Wrap>, seam: f32, out: &mut Vec<(Vec3, Vec3)>) {
        match s {
            Shape3::Union { shapes, smooth } | Shape3::Intersect { shapes, smooth } => {
                for c in shapes {
                    walk(c, wraps, seam + smooth.abs(), out);
                }
            }
            Shape3::Subtract { base, cut, smooth } => {
                walk(base, wraps, seam + smooth.abs(), out);
                for c in cut {
                    walk(c, wraps, seam + smooth.abs(), out);
                }
            }
            Shape3::Move {
                at,
                turn,
                scale,
                shape,
            } => {
                wraps.push(Wrap::Move(*at, *turn, *scale));
                walk(shape, wraps, seam, out);
                wraps.pop();
            }
            Shape3::Paint { shape, .. } | Shape3::Animate { shape, .. } => {
                walk(shape, wraps, seam, out)
            }
            Shape3::Mirror {
                axis,
                smooth,
                shape,
            } => {
                wraps.push(Wrap::Mirror(*axis));
                walk(shape, wraps, seam + smooth.abs(), out);
                wraps.pop();
            }
            Shape3::Repeat {
                count,
                step,
                smooth,
                shape,
            } => {
                wraps.push(Wrap::Repeat(*count, *step));
                walk(shape, wraps, seam + smooth.abs(), out);
                wraps.pop();
            }
            leaf => {
                let mut placed = leaf.clone();
                for w in wraps.iter().rev() {
                    placed = match w.clone() {
                        Wrap::Move(at, turn, scale) => Shape3::Move {
                            at,
                            turn,
                            scale,
                            shape: Box::new(placed),
                        },
                        Wrap::Mirror(axis) => Shape3::Mirror {
                            axis,
                            smooth: 0.0,
                            shape: Box::new(placed),
                        },
                        Wrap::Repeat(count, step) => Shape3::Repeat {
                            count,
                            step,
                            smooth: 0.0,
                            shape: Box::new(placed),
                        },
                    };
                }
                if let Some((lo, hi)) = placed.bounds_box() {
                    out.push((lo - Vec3::splat(seam), hi + Vec3::splat(seam)));
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(shape, &mut Vec::new(), 0.0, &mut out);
    out
}

/// Итог замера кирпичей модели.
#[derive(Clone, Debug, PartialEq)]
pub struct BrickStats {
    /// Кирпичей у поверхности и всего в решётке.
    pub surface: usize,
    pub total: usize,
    /// Правок и кирпичей поверхности, которые задевает правка: в среднем и наибольшее.
    pub edits: usize,
    pub per_edit_mean: f64,
    pub per_edit_max: usize,
    /// Деталей в списке кирпича в среднем.
    pub list_mean: f64,
}

/// Кирпичи модели при шаге `voxel`: сколько их и сколько задевает одна правка.
pub fn brick_stats(
    shape: &Shape3,
    voxel: f32,
) -> Result<(BrickStats, ModelParts, BrickGrid, Vec<SurfaceBrick>), CompileError> {
    let model = ModelParts::new(shape)?;
    let (lo, hi) = shape
        .bounds_box()
        .unwrap_or((Vec3::splat(-1.0), Vec3::splat(1.0)));
    let grid = BrickGrid::covering(lo, hi, voxel);
    let bricks = surface_bricks(&model, &grid);
    let set: HashSet<IVec3> = bricks.iter().map(|b| b.at).collect();
    let edits = edit_boxes(shape);
    let reach = band(voxel);
    let counts: Vec<usize> = edits
        .iter()
        .map(|&(lo, hi)| {
            grid.bricks_in(lo - Vec3::splat(reach), hi + Vec3::splat(reach))
                .filter(|b| set.contains(b))
                .count()
        })
        .collect();
    let stats = BrickStats {
        surface: bricks.len(),
        total: grid.count(),
        edits: edits.len(),
        per_edit_mean: counts.iter().sum::<usize>() as f64 / counts.len().max(1) as f64,
        per_edit_max: counts.iter().copied().max().unwrap_or(0),
        list_mean: bricks.iter().map(|b| b.list.len()).sum::<usize>() as f64
            / bricks.len().max(1) as f64,
    };
    Ok((stats, model, grid, bricks))
}

/// Оценка списков правок по экранным тайлам (ступень 2 плана): сколько правок в среднем в
/// списке тайла `tile`×`tile` пикселей кадра `width`×`height` — среди тайлов, где есть
/// хоть одна правка. Правка попадает в тайл, если проекция её коробки задевает тайл;
/// коробка, у которой угол позади камеры, задевает весь кадр. Ответ: (среднее, тайлов).
pub fn tile_lists(
    boxes: &[(Vec3, Vec3)],
    camera: &Camera3D,
    width: u32,
    height: u32,
    tile: u32,
) -> (f64, usize) {
    let (tx, ty) = (
        width.div_ceil(tile) as usize,
        height.div_ceil(tile) as usize,
    );
    let aspect = width as f32 / height as f32;
    let mut counts = vec![0u32; tx * ty];
    for &(lo, hi) in boxes {
        let mut min = [f32::MAX; 2];
        let mut max = [f32::MIN; 2];
        let mut behind = false;
        for c in 0..8 {
            let p = Vec3::new(
                if c & 1 == 0 { lo.x } else { hi.x },
                if c & 2 == 0 { lo.y } else { hi.y },
                if c & 4 == 0 { lo.z } else { hi.z },
            );
            match camera.project(p, aspect) {
                Some(s) => {
                    min = [min[0].min(s.x), min[1].min(s.y)];
                    max = [max[0].max(s.x), max[1].max(s.y)];
                }
                None => behind = true,
            }
        }
        let (x0, x1, y0, y1) = if behind {
            (0, tx - 1, 0, ty - 1)
        } else {
            if max[0] < -1.0 || min[0] > 1.0 || max[1] < -1.0 || min[1] > 1.0 {
                continue;
            }
            let to_tile = |v: f32, n: usize, px: u32| {
                (((v.clamp(-1.0, 1.0) * 0.5 + 0.5) * px as f32) as usize / tile as usize).min(n - 1)
            };
            // Y экрана вверх, тайлы — сверху вниз; для счёта всё равно.
            (
                to_tile(min[0], tx, width),
                to_tile(max[0], tx, width),
                to_tile(min[1], ty, height),
                to_tile(max[1], ty, height),
            )
        };
        for y in y0..=y1 {
            for x in x0..=x1 {
                counts[y * tx + x] += 1;
            }
        }
    }
    let used: Vec<u32> = counts.into_iter().filter(|&c| c > 0).collect();
    let mean = used.iter().map(|&c| f64::from(c)).sum::<f64>() / used.len().max(1) as f64;
    (mean, used.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ball_and_box() -> Shape3 {
        Shape3::Union {
            smooth: 0.05,
            shapes: vec![
                Shape3::Sphere { radius: 0.3 },
                Shape3::Box {
                    size: [0.2, 0.6, 0.2],
                    round: 0.0,
                }
                .at([0.3, 0.0, 0.0]),
            ],
        }
    }

    #[test]
    fn byte_keeps_distance_within_band_step() {
        let band = 0.02;
        for k in -300..=300 {
            let d = k as f32 * 0.0001;
            let back = decode(encode(d, band), band);
            assert!(
                (back - d.clamp(-band, band)).abs() <= band / 255.0 + 1e-6,
                "{d}"
            );
        }
    }

    #[test]
    fn baked_brick_matches_the_shape() {
        // Выборка кирпича в его клетках — расстояние формы с ошибкой не больше
        // округления байта и трилинейной оценки (шаг × 0,87 у плавной формы меньше).
        let shape = ball_and_box();
        let voxel = 0.01;
        let (stats, model, grid, bricks) = brick_stats(&shape, voxel).unwrap();
        assert!(
            stats.surface > 0 && stats.surface < stats.total / 2,
            "{stats:?}"
        );
        let band = band(voxel);
        let mut worst = 0.0f32;
        for b in bricks.iter().step_by(7) {
            let values = bake_brick(&model, &grid, b);
            let (lo, hi) = grid.brick_box(b.at);
            for n in 0..50 {
                let t = Vec3::new(
                    (n as f32 * 0.37).fract(),
                    (n as f32 * 0.61).fract(),
                    (n as f32 * 0.83).fract(),
                );
                let p = lo + (hi - lo) * t;
                let truth = shape.distance(p).clamp(-band, band);
                let got = sample_brick(&values, &grid, b.at, p);
                worst = worst.max((got - truth).abs());
            }
        }
        assert!(worst <= voxel * 0.87 + band / 255.0, "ошибка {worst}");
    }

    #[test]
    fn every_surface_point_is_in_a_brick() {
        // Точки на поверхности формы всегда лежат в заведённом кирпиче.
        let shape = ball_and_box();
        let (_, _, grid, bricks) = brick_stats(&shape, 0.01).unwrap();
        let set: HashSet<IVec3> = bricks.iter().map(|b| b.at).collect();
        for n in 0..2000 {
            let a = n as f32 * 2.399_963;
            let y = 1.0 - 2.0 * (n as f32 + 0.5) / 2000.0;
            let dir = Vec3::new(
                (1.0 - y * y).sqrt() * a.cos(),
                y,
                (1.0 - y * y).sqrt() * a.sin(),
            );
            // Луч из середины до поверхности шагами.
            let mut t = 0.0;
            while shape.distance(dir * t) < -1e-4 {
                t += 0.001;
            }
            let p = dir * t;
            let side = grid.side();
            let at = ((p - grid.origin) / side).floor().as_ivec3();
            assert!(set.contains(&at), "точка {p} вне кирпичей");
        }
    }

    #[test]
    fn edit_boxes_cover_mirror_and_repeat_copies() {
        let shape = Shape3::Mirror {
            axis: crate::shape3d::Axis::X,
            smooth: 0.0,
            shape: Box::new(Shape3::Repeat {
                count: 3,
                step: [0.0, 0.0, 1.0],
                smooth: 0.1,
                shape: Box::new(Shape3::Sphere { radius: 0.1 }.at([1.0, 0.0, 0.0])),
            }),
        };
        let boxes = edit_boxes(&shape);
        assert_eq!(boxes.len(), 1);
        let (lo, hi) = boxes[0];
        assert!(lo.x <= -1.1 && hi.x >= 1.1, "{lo} {hi}");
        assert!(lo.z <= -0.19 && hi.z >= 2.19, "{lo} {hi}");
    }

    #[test]
    fn tiles_count_only_edits_on_them() {
        // Две маленькие правки далеко друг от друга: в каждом занятом тайле одна.
        let boxes = [
            (Vec3::new(-1.05, -0.05, -0.05), Vec3::new(-0.95, 0.05, 0.05)),
            (Vec3::new(0.95, -0.05, -0.05), Vec3::new(1.05, 0.05, 0.05)),
        ];
        let camera = Camera3D::looking_at(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
        let (mean, tiles) = tile_lists(&boxes, &camera, 1920, 1080, 16);
        assert_eq!(mean, 1.0);
        assert!(tiles >= 2);
    }
}
