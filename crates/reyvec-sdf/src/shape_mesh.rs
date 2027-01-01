//! Сетка из формы (8.20а, план «режим "треугольники" для 3D»): поверхность формы SDF
//! превращается в треугольники один раз, на процессоре, чтобы слабая видеокарта рисовала
//! её растеризацией, а не лучами.
//!
//! Способ — «двойной контур» (dual contouring): форма считается в узлах ровной объёмной
//! сетки; в каждой клетке, где знак расстояния меняется (поверхность проходит через
//! клетку), ставится одна вершина; на каждом ребре сетки со сменой знака четыре клетки
//! вокруг него дают четырёхугольник. Вершина клетки — точка, ближе всего лежащая ко всем
//! касательным плоскостям в местах, где поверхность пересекает рёбра клетки (QEF). Так
//! острые рёбра и углы коробок остаются острыми, а не срезаются, как у простого
//! усреднения. Нормаль вершины — наклон поля (градиент), а не грани: свет ложится так
//! же, как у лучей.
//!
//! Одинаковые формы в разных местах (станки завода) дают одну сетку: [`MeshCache`]
//! снимает с формы внешние сдвиги и повороты ([`split_rigid`]) и хранит сетки по
//! программе того, что осталось.
//!
//! Чего сетка не умеет: детали тоньше клетки могут пропасть, плавные слияния становятся
//! мелкими гранями. Размер клетки задаёт [`MeshSettings`].

use std::collections::HashMap;
use std::sync::Arc;

use glam::{Mat3, Vec3};

use crate::shape3d::{CompileError, Program, Shape3, compile, rotation};

/// Как мелко строить сетку.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshSettings {
    /// Клетка не крупнее этого (метры).
    pub max_cell: f32,
    /// На длинную сторону формы не меньше стольких клеток (мелкие формы — мельче клетка).
    pub min_cells: u32,
    /// Узлов поля на форму не больше этого: очень большие формы получают клетку крупнее
    /// `max_cell`. Считается по объёму коробки, поэтому длинная тонкая стена остаётся с
    /// мелкой клеткой и не теряет толщину.
    pub max_samples: u32,
    /// Упрощение (8.20а2, [`crate::mesh_simplify`]): поверхность сетки не дальше этого от
    /// формы (метры; не больше четверти клетки). 0 — не упрощать.
    pub max_error: f32,
}

impl Default for MeshSettings {
    fn default() -> Self {
        Self {
            max_cell: 0.025,
            min_cells: 24,
            max_samples: 2_000_000,
            max_error: 0.004,
        }
    }
}

impl MeshSettings {
    /// Клетка для формы с коробкой размером `size`.
    pub fn cell(&self, size: Vec3) -> f32 {
        let longest = size.max_element();
        let wanted = (longest / self.min_cells.max(1) as f32).min(self.max_cell);
        // Узлов примерно (size / cell + 4) по каждой оси.
        let samples = |c: f32| {
            let n = size / c + 4.0;
            n.x * n.y * n.z
        };
        let mut cell = wanted.max(1e-4);
        while samples(cell) > self.max_samples as f32 {
            cell *= 1.25;
        }
        cell
    }
}

/// Поле расстояний, по которому строится сетка (Тр.3): программа формы ([`Program`]) или
/// другое поле — например, поле копаемой земли из кирпичей. Расстояние не должно
/// завышать настоящее (на этом держатся отсев пустых кусков и проверки упрощения).
pub trait Field3: Sync {
    /// Расстояние до поверхности (минус — внутри) и материал ближайшей части.
    fn distance(&self, p: Vec3) -> (f32, u32);

    /// Коробка, в которой лежит вся поверхность; `None` — не ограничена.
    fn bounds(&self) -> Option<(Vec3, Vec3)> {
        None
    }
}

impl Field3 for Program {
    fn distance(&self, p: Vec3) -> (f32, u32) {
        Program::distance(self, p)
    }

    fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.bounds_box
    }
}

/// Сетка формы в её координатах.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeMesh {
    pub positions: Vec<Vec3>,
    /// Единичная нормаль в каждой вершине (наружу).
    pub normals: Vec<Vec3>,
    /// Материал в каждой вершине: материал ближайшей части формы.
    pub materials: Vec<u32>,
    /// Тройки номеров вершин, обход против часовой стрелки снаружи.
    pub indices: Vec<u32>,
    /// Размер клетки, по которой строилась сетка (метры).
    pub cell: f32,
}

impl ShapeMesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Наибольшее расстояние от сетки до поверхности формы: по вершинам и серединам
    /// треугольников (`program` — та же форма, в тех же координатах).
    pub fn max_error<F: Field3 + ?Sized>(&self, program: &F) -> f32 {
        let d = |p: Vec3| program.distance(p).0.abs();
        let at_vertices = self.positions.iter().map(|&p| d(p)).fold(0.0, f32::max);
        self.indices
            .chunks_exact(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| self.positions[t[k] as usize]);
                d((a + b + c) / 3.0)
            })
            .fold(at_vertices, f32::max)
    }
}

/// Сетка формы `program` (в её координатах) или `None`, если форма бесконечна (пол,
/// поле уровня) или пуста.
pub fn mesh_program(program: &Program, settings: &MeshSettings) -> Option<ShapeMesh> {
    let (lo, hi) = program.bounds_box?;
    let size = hi - lo;
    if !size.is_finite() || size.max_element() <= 0.0 {
        return None;
    }
    let cell = settings.cell(size);
    // Поле лишь на клетку с лишним шире коробки: поверхность может лежать на самой её
    // границе, а знак нужен с обеих сторон.
    let origin = lo - Vec3::splat(1.5 * cell);
    let n = ((size + Vec3::splat(3.0 * cell)) / cell)
        .ceil()
        .as_uvec3()
        .max(glam::UVec3::splat(2))
        + 1;
    let grid = Grid {
        origin,
        base: [0; 3],
        cell,
        n: [n.x as usize, n.y as usize, n.z as usize],
    };
    let values = sample(program, &grid);
    let mut mesh = contour(program, &grid, &values, None);
    if settings.max_error > 0.0 {
        let tolerance = settings.max_error.min(0.25 * cell);
        crate::mesh_simplify::simplify(&mut mesh, program, tolerance);
        crate::mesh_simplify::split_normals(&mut mesh, program);
    }
    crate::mesh_borders::refine_borders(&mut mesh, program, crate::mesh_borders::BORDER_LEVELS);
    (!mesh.indices.is_empty()).then_some(mesh)
}

/// Теряет ли сетка формы детали (Тр.4б): у большой формы клетка крупнее
/// `settings.max_cell` (узлов не больше `max_samples`), и тонкие части — перила, прутья,
/// кромки — проходят между узлами, не меняя знак поля: сетка их не видит. Такие места
/// видны по узлам сетки той же клетки: поле снаружи, ближе полклетки к поверхности и не
/// больше, чем у всех шести соседей (ямка поля у тонкой части). `true`, если таких узлов
/// не меньше `LOST_DETAIL_NODES`. У формы с клеткой `max_cell` — всегда `false`: её сетка
/// и так самая мелкая.
pub fn loses_detail(program: &Program, settings: &MeshSettings) -> bool {
    let Some((lo, hi)) = program.bounds_box else {
        return false;
    };
    let size = hi - lo;
    if !size.is_finite() || size.max_element() <= 0.0 {
        return false;
    }
    let cell = settings.cell(size);
    if cell <= settings.max_cell * 1.01 {
        return false;
    }
    let origin = lo - Vec3::splat(1.5 * cell);
    let n = ((size + Vec3::splat(3.0 * cell)) / cell)
        .ceil()
        .as_uvec3()
        .max(glam::UVec3::splat(2))
        + 1;
    let grid = Grid {
        origin,
        base: [0; 3],
        cell,
        n: [n.x as usize, n.y as usize, n.z as usize],
    };
    let values = sample(program, &grid);
    lost_nodes(&grid, &values) >= LOST_DETAIL_NODES
}

/// Сколько узлов-«ямок» у тонких частей нужно, чтобы считать, что сетка теряет детали.
pub const LOST_DETAIL_NODES: usize = 16;

/// Узлы снаружи формы ближе полклетки к поверхности, у которых ни один из шести соседей
/// не ближе: поле проходит рядом с нулём, но знак не меняет.
fn lost_nodes(grid: &Grid, values: &[f32]) -> usize {
    let [nx, ny, nz] = grid.n;
    let half = 0.5 * grid.cell;
    let mut count = 0;
    for z in 1..nz - 1 {
        for y in 1..ny - 1 {
            for x in 1..nx - 1 {
                let v = values[grid.index(x, y, z)];
                if !(v > 0.0 && v < half) {
                    continue;
                }
                let around = [
                    grid.index(x - 1, y, z),
                    grid.index(x + 1, y, z),
                    grid.index(x, y - 1, z),
                    grid.index(x, y + 1, z),
                    grid.index(x, y, z - 1),
                    grid.index(x, y, z + 1),
                ];
                if around.iter().all(|&i| values[i] >= v) {
                    count += 1;
                }
            }
        }
    }
    count
}

/// Ровная объёмная сетка узлов: `n` узлов по каждой оси, узел `i` стоит в
/// `origin + (base + i) · cell`. У кусков (Тр.2, [`crate::chunk_mesh`]) `origin` ноль, а
/// `base` — целый номер первого узла в мире: общий узел двух соседних кусков считается
/// одним и тем же выражением, до бита, и края кусков сходятся без щелей.
pub(crate) struct Grid {
    pub(crate) origin: Vec3,
    pub(crate) base: [i64; 3],
    pub(crate) cell: f32,
    pub(crate) n: [usize; 3],
}

impl Grid {
    pub(crate) fn index(&self, x: usize, y: usize, z: usize) -> usize {
        x + self.n[0] * (y + self.n[1] * z)
    }

    pub(crate) fn point(&self, x: usize, y: usize, z: usize) -> Vec3 {
        let [bx, by, bz] = self.base;
        self.origin
            + Vec3::new(
                (bx + x as i64) as f32,
                (by + y as i64) as f32,
                (bz + z as i64) as f32,
            ) * self.cell
    }
}

/// Расстояния во всех узлах: слои по Z делятся между потоками процессора.
pub(crate) fn sample<F: Field3 + ?Sized>(program: &F, grid: &Grid) -> Vec<f32> {
    let [nx, ny, nz] = grid.n;
    let layer = nx * ny;
    let mut values = vec![0.0f32; layer * nz];
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 16);
    let per = nz.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (chunk, out) in values.chunks_mut(layer * per).enumerate() {
            scope.spawn(move || {
                for (k, v) in out.iter_mut().enumerate() {
                    let i = chunk * layer * per + k;
                    let (x, y, z) = (i % nx, (i / nx) % ny, i / layer);
                    *v = program.distance(grid.point(x, y, z)).0;
                }
            });
        }
    });
    values
}

/// Наклон поля в точке (не нормированный): четыре выборки по вершинам тетраэдра.
fn gradient<F: Field3 + ?Sized>(program: &F, p: Vec3, h: f32) -> Vec3 {
    let k = [
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::new(1.0, 1.0, 1.0),
    ];
    k.iter()
        .map(|&k| k * program.distance(p + k * h).0)
        .fold(Vec3::ZERO, |a, b| a + b)
}

pub(crate) fn normal_at<F: Field3 + ?Sized>(program: &F, p: Vec3, h: f32) -> Vec3 {
    gradient(program, p, h).try_normalize().unwrap_or(Vec3::Y)
}

/// Насколько вершина держится за середину точек пересечения, когда плоскости не задают
/// её однозначно (плоская стенка, ребро): без этого точка уплывает вдоль плоскости.
const QEF_PULL: f32 = 0.05;

/// Углы клетки и её 12 рёбер (пары углов).
const CORNERS: [[usize; 3]; 8] = [
    [0, 0, 0],
    [1, 0, 0],
    [0, 1, 0],
    [1, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [0, 1, 1],
    [1, 1, 1],
];
const EDGES: [[usize; 2]; 12] = [
    [0, 1],
    [2, 3],
    [4, 5],
    [6, 7],
    [0, 2],
    [1, 3],
    [4, 6],
    [5, 7],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];

/// Поверхность по узлам `values`. `owned` (куски, Тр.2): четырёхугольник ставится только
/// на ребре, первый узел которого по всем осям лежит в `owned[0]..owned[1]` (номера узлов
/// этой сетки), — так ребро на границе двух кусков достаётся ровно одному из них.
/// Вершины, которые ни один четырёхугольник не взял, выбрасываются.
pub(crate) fn contour<F: Field3 + ?Sized>(
    program: &F,
    grid: &Grid,
    values: &[f32],
    owned: Option<[usize; 2]>,
) -> ShapeMesh {
    let [nx, ny, nz] = grid.n;
    let (cx, cy, cz) = (nx - 1, ny - 1, nz - 1);
    let cell_index = |x: usize, y: usize, z: usize| x + cx * (y + cy * z);
    let mut vertex_of = vec![u32::MAX; cx * cy * cz];
    let mut mesh = ShapeMesh {
        cell: grid.cell,
        ..ShapeMesh::default()
    };
    let h = grid.cell * 0.05;
    let inside = |v: f32| v < 0.0;

    // Вершины: по одной в клетке, через которую проходит поверхность.
    for z in 0..cz {
        for y in 0..cy {
            for x in 0..cx {
                let d = CORNERS.map(|[i, j, k]| values[grid.index(x + i, y + j, z + k)]);
                let mask = d.iter().filter(|&&v| inside(v)).count();
                if mask == 0 || mask == 8 {
                    continue;
                }
                let base = grid.point(x, y, z);
                let corner = |c: usize| base + Vec3::from(CORNERS[c].map(|v| v as f32)) * grid.cell;
                let mut ata = Mat3::ZERO;
                let mut atb = Vec3::ZERO;
                let mut mass = Vec3::ZERO;
                let mut count = 0.0;
                for [a, b] in EDGES {
                    if inside(d[a]) == inside(d[b]) {
                        continue;
                    }
                    let t = (d[a] / (d[a] - d[b])).clamp(0.0, 1.0);
                    let p = corner(a).lerp(corner(b), t);
                    let n = normal_at(program, p, h);
                    ata += Mat3::from_cols(n * n.x, n * n.y, n * n.z);
                    atb += n * n.dot(p);
                    mass += p;
                    count += 1.0;
                }
                let center = mass / count;
                let system = ata + Mat3::from_diagonal(Vec3::splat(QEF_PULL));
                let mut p = if system.determinant().abs() > 1e-12 {
                    system.inverse() * (atb + center * QEF_PULL)
                } else {
                    center
                };
                if !p.is_finite() {
                    p = center;
                }
                // На поверхность: точка QEF у скруглённого ребра — там, где сошлись бы
                // плоскости без скругления, на миллиметры снаружи формы, и ребро сетки
                // выходило острым. У острого угла расстояние и так ноль.
                for _ in 0..2 {
                    let d = program.distance(p).0;
                    p -= normal_at(program, p, h) * d;
                }
                // Точка не выходит из своей клетки: иначе соседние грани заворачиваются.
                p = p.clamp(base, base + Vec3::splat(grid.cell));
                vertex_of[cell_index(x, y, z)] = mesh.positions.len() as u32;
                let (_, material) = program.distance(p);
                mesh.positions.push(p);
                mesh.normals.push(normal_at(program, p, h));
                mesh.materials.push(material);
            }
        }
    }

    // Четырёхугольники: на каждом ребре сетки со сменой знака — из вершин четырёх
    // клеток вокруг него.
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let here = values[grid.index(x, y, z)];
                for axis in 0..3 {
                    let step = [x, y, z];
                    let mut next = step;
                    next[axis] += 1;
                    if next[axis] >= grid.n[axis] {
                        continue;
                    }
                    let there = values[grid.index(next[0], next[1], next[2])];
                    if inside(here) == inside(there) {
                        continue;
                    }
                    let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
                    if step[b] == 0 || step[c] == 0 {
                        continue;
                    }
                    if let Some([lo, hi]) = owned
                        && step.iter().any(|&k| k < lo || k >= hi)
                    {
                        continue;
                    }
                    let around = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j)| {
                        let mut cell = step;
                        cell[b] -= i;
                        cell[c] -= j;
                        if cell[0] >= cx || cell[1] >= cy || cell[2] >= cz {
                            return u32::MAX;
                        }
                        vertex_of[cell_index(cell[0], cell[1], cell[2])]
                    });
                    if around.contains(&u32::MAX) {
                        continue;
                    }
                    // Наружу смотрит сторона, где расстояние больше.
                    let mut outward = Vec3::ZERO;
                    outward[axis] = if inside(here) { 1.0 } else { -1.0 };
                    push_quad(&mut mesh, around, outward);
                }
            }
        }
    }
    if owned.is_some() {
        drop_unused_vertices(&mut mesh);
    }
    mesh
}

/// Убрать вершины, на которые не ссылается ни один треугольник (вершины клеток запаса
/// у куска), и перенумеровать остальные по порядку.
fn drop_unused_vertices(mesh: &mut ShapeMesh) {
    let mut new_of = vec![u32::MAX; mesh.positions.len()];
    for &i in &mesh.indices {
        new_of[i as usize] = 0;
    }
    let mut keep = 0usize;
    for (old, slot) in new_of.iter_mut().enumerate() {
        if *slot == u32::MAX {
            continue;
        }
        *slot = keep as u32;
        mesh.positions[keep] = mesh.positions[old];
        mesh.normals[keep] = mesh.normals[old];
        mesh.materials[keep] = mesh.materials[old];
        keep += 1;
    }
    mesh.positions.truncate(keep);
    mesh.normals.truncate(keep);
    mesh.materials.truncate(keep);
    for i in &mut mesh.indices {
        *i = new_of[*i as usize];
    }
}

/// Два треугольника из четырёх вершин по кругу, лицом к `outward`. Диагональ — та, при
/// которой оба треугольника лучше смотрят вдоль нормалей своих вершин: у острого ребра,
/// идущего наискосок к сетке, другая диагональ складывает четырёхугольник внутрь.
fn push_quad(mesh: &mut ShapeMesh, q: [u32; 4], outward: Vec3) {
    let p = q.map(|i| mesh.positions[i as usize]);
    let n = q.map(|i| mesh.normals[i as usize]);
    // Обход (0, 1, 2, 3) вокруг ребра оси смотрит вдоль оси (клетки идут против часовой
    // стрелки в плоскости двух других осей): разворачиваем, если наружу — против оси.
    // По числам, а не по месту вершин: у сложенного четырёхугольника (вершины прижаты к
    // стенкам клеток) место давало не тот обход, и в сетке оставалась дыра.
    let flip = outward.x + outward.y + outward.z < 0.0;
    let orient = |t: [usize; 3]| if flip { [t[0], t[2], t[1]] } else { t };
    let score = |t: [usize; 3]| {
        let face = (p[t[1]] - p[t[0]]).cross(p[t[2]] - p[t[0]]);
        let normal = n[t[0]] + n[t[1]] + n[t[2]];
        face.normalize_or_zero().dot(normal.normalize_or_zero())
    };
    let splits = [
        [orient([0, 1, 2]), orient([0, 2, 3])],
        [orient([0, 1, 3]), orient([1, 2, 3])],
    ];
    let quality = |s: &[[usize; 3]; 2]| score(s[0]).min(score(s[1]));
    let best = if quality(&splits[0]) >= quality(&splits[1]) {
        splits[0]
    } else {
        splits[1]
    };
    // Треугольник нулевой площади (вершины на одной прямой) тоже остаётся: без него в
    // сетке дыра. Упрощение уберёт его вместе с вершиной.
    for t in best {
        mesh.indices.extend(t.map(|k| q[k]));
    }
}

/// Сдвиг, поворот и увеличение формы как целого: точка формы `p` в мире — `at + rot · p · scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rigid {
    pub at: Vec3,
    pub rot: Mat3,
    pub scale: f32,
}

impl Rigid {
    pub const IDENTITY: Self = Self {
        at: Vec3::ZERO,
        rot: Mat3::IDENTITY,
        scale: 1.0,
    };

    pub fn apply(&self, p: Vec3) -> Vec3 {
        self.at + self.rot * (p * self.scale)
    }

    /// Сначала `inner`, потом `self`.
    fn then_inner(self, inner: Rigid) -> Self {
        Self {
            at: self.apply(inner.at),
            rot: self.rot * inner.rot,
            scale: self.scale * inner.scale,
        }
    }
}

/// Форма без внешних сдвигов: все `Move` сверху дерева (и под `Paint` тоже) сняты и
/// собраны в одно [`Rigid`]. Материал `Paint` остаётся у формы — он часть сетки.
pub fn split_rigid(shape: &Shape3) -> (Rigid, Shape3) {
    let mut rigid = Rigid::IDENTITY;
    let mut paint = None;
    let mut s = shape;
    loop {
        match s {
            Shape3::Move {
                at,
                turn,
                scale,
                shape,
            } => {
                rigid = rigid.then_inner(Rigid {
                    at: Vec3::from(*at),
                    rot: rotation(*turn),
                    scale: *scale,
                });
                s = shape;
            }
            // Внешний материал задаётся только самым внешним Paint: внутренний его
            // перекрывает, поэтому при спуске запоминается первый.
            Shape3::Paint { material, shape } if matches!(**shape, Shape3::Move { .. }) => {
                paint.get_or_insert(*material);
                s = shape;
            }
            _ => break,
        }
    }
    let local = match paint {
        Some(material) => s.clone().paint(material),
        None => s.clone(),
    };
    (rigid, local)
}

/// Сетки одинаковых форм: одна на все копии. Ключ — слова программы формы без внешних
/// сдвигов (одинаковые слова — одинаковая форма).
#[derive(Default)]
pub struct MeshCache {
    settings: MeshSettings,
    /// Номер сетки в `list` (`None` — у формы сетки нет).
    keys: HashMap<Vec<u32>, Option<usize>>,
    list: Vec<Arc<ShapeMesh>>,
    /// Сколько раз сетка нашлась готовой.
    pub hits: usize,
}

/// Одна форма сцены в виде сетки: какая сетка и где она стоит.
#[derive(Clone, Debug)]
pub struct MeshInstance {
    pub mesh: Arc<ShapeMesh>,
    /// Номер сетки среди разных ([`SceneMeshes::meshes`]).
    pub index: usize,
    pub place: Rigid,
}

impl MeshCache {
    pub fn new(settings: MeshSettings) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    /// Сколько разных сеток построено (без пустых и бесконечных форм).
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Все треугольники разных сеток.
    pub fn triangle_count(&self) -> usize {
        self.list.iter().map(|m| m.triangle_count()).sum()
    }

    /// Сетка формы и где она стоит; `None` — форма бесконечна или пуста.
    pub fn get(&mut self, shape: &Shape3) -> Result<Option<MeshInstance>, CompileError> {
        let (place, local) = split_rigid(shape);
        let program = compile(&local)?;
        let index = match self.keys.get(&program.words) {
            Some(&found) => {
                self.hits += 1;
                found
            }
            None => {
                let index = mesh_program(&program, &self.settings).map(|mesh| {
                    self.list.push(Arc::new(mesh));
                    self.list.len() - 1
                });
                self.keys.insert(program.words, index);
                index
            }
        };
        Ok(index.map(|index| MeshInstance {
            mesh: self.list[index].clone(),
            index,
            place,
        }))
    }
}

/// Сетки всех форм сцены: по одной записи на форму (`None` — без сетки).
#[derive(Debug, Default)]
pub struct SceneMeshes {
    pub instances: Vec<Option<MeshInstance>>,
    /// Разные сетки по номерам [`MeshInstance::index`].
    pub meshes: Vec<Arc<ShapeMesh>>,
    /// Разных сеток.
    pub unique: usize,
    /// Треугольников во всех разных сетках.
    pub triangles: usize,
}

/// Строит сетки для форм `shapes` (обычно [`crate::SpaceFrame::shapes`]). Формы, которые
/// не собираются в программу, остаются без сетки.
pub fn mesh_shapes(shapes: &[Shape3], settings: &MeshSettings) -> SceneMeshes {
    mesh_shapes_except(shapes, settings, &[])
}

/// То же, но формы с `skip[i] == true` остаются без сетки (меняющиеся во времени, 8.20е).
pub fn mesh_shapes_except(
    shapes: &[Shape3],
    settings: &MeshSettings,
    skip: &[bool],
) -> SceneMeshes {
    mesh_shapes_in(shapes, settings, skip, None)
}

/// Сетка программы формы как производная хранилища файлов (Ар.4в): ключ — стабильный
/// хэш слов программы локальной формы (после [`split_rigid`], материал уже в словах) и
/// настроек сетки. Одна и та же форма в любой сцене и после перезагрузки — один расчёт.
#[derive(Clone, Copy, Debug)]
pub struct ShapeMeshDerive(pub MeshSettings);

impl reyvec_assets::Derive for ShapeMeshDerive {
    type Input = Program;
    type Out = ShapeMesh;

    fn key(&self, program: &Program) -> u64 {
        let s = &self.0;
        reyvec_assets::stable_hash_of(&(
            "сетка формы, граница материалов мелкая (Тр.4в)",
            &program.words,
            s.max_cell.to_bits(),
            s.min_cells,
            s.max_samples,
            s.max_error.to_bits(),
        ))
    }

    fn derive(&self, program: &Program) -> Option<ShapeMesh> {
        mesh_program(program, &self.0)
    }
}

/// Как [`mesh_shapes_except`]; с хранилищем `assets` готовые сетки берутся из него, а
/// недостающие кладутся туда (Ар.4в). Сетки, которые эта сцена не просила, хранилище
/// забывает: в памяти — сетки последней сцены.
pub fn mesh_shapes_in(
    shapes: &[Shape3],
    settings: &MeshSettings,
    skip: &[bool],
    assets: Option<&reyvec_assets::Assets>,
) -> SceneMeshes {
    // Сначала формы сводятся к разным программам (по порядку первого появления), потом
    // разные сетки строятся сразу на всех ядрах: в больших сценах их сотни, и по одной
    // постройка шла минутами. Порядок и номера сеток те же, что при постройке по одной.
    let mut keys: HashMap<Vec<u32>, usize> = HashMap::new();
    let mut programs: Vec<Program> = Vec::new();
    let placed: Vec<Option<(Rigid, usize)>> = shapes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if skip.get(i).copied().unwrap_or(false) {
                return None;
            }
            let (place, local) = split_rigid(s);
            let program = compile(&local).ok()?;
            let next = programs.len();
            let slot = *keys.entry(program.words.clone()).or_insert(next);
            if slot == next {
                programs.push(program);
            }
            Some((place, slot))
        })
        .collect();
    let built: Vec<Option<Arc<ShapeMesh>>> = match assets {
        Some(assets) => {
            let built = assets.derive_many(&ShapeMeshDerive(*settings), &programs);
            assets.forget_unused::<ShapeMeshDerive>();
            built
        }
        None => mesh_programs(&programs, settings)
            .into_iter()
            .map(|m| m.map(Arc::new))
            .collect(),
    };
    let mut index_of = vec![None; built.len()];
    let mut meshes = Vec::new();
    for (slot, mesh) in built.into_iter().enumerate() {
        if let Some(mesh) = mesh {
            index_of[slot] = Some(meshes.len());
            meshes.push(mesh);
        }
    }
    let instances = placed
        .into_iter()
        .map(|p| {
            let (place, slot) = p?;
            let index = index_of[slot]?;
            Some(MeshInstance {
                mesh: meshes[index].clone(),
                index,
                place,
            })
        })
        .collect();
    SceneMeshes {
        instances,
        unique: meshes.len(),
        triangles: meshes.iter().map(|m| m.triangle_count()).sum(),
        meshes,
    }
}

/// Сетки программ `programs` на всех ядрах процессора: каждый поток берёт следующую
/// непостроенную. Результат — по порядку `programs`.
fn mesh_programs(programs: &[Program], settings: &MeshSettings) -> Vec<Option<ShapeMesh>> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 16)
        .min(programs.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<Option<ShapeMesh>> = (0..programs.len()).map(|_| None).collect();
    let done: Vec<Vec<(usize, Option<ShapeMesh>)>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(program) = programs.get(i) else {
                            break;
                        };
                        mine.push((i, mesh_program(program, settings)));
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().expect("поток сеток упал"))
            .collect()
    });
    for (i, mesh) in done.into_iter().flatten() {
        out[i] = mesh;
    }
    out
}
