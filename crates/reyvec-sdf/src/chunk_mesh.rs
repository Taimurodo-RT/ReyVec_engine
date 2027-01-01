//! Сетка формы кусками (Тр.2, план «больше треугольников»): большая форма (земля, которую
//! копают, длинная стена, целый уровень) строится не одной сеткой, а кубами-кусками.
//! Кусок можно пересобрать отдельно (выкопали яму — меняются два-три куска, не весь мир)
//! и взять крупнее вдали (уровни детализации).
//!
//! Способ тот же, что у целой формы ([`crate::shape_mesh`], «двойной контур» с QEF, острые
//! рёбра остаются острыми). Кусок — куб из `cells³` клеток; клетка уровня `lod` вдвое
//! крупнее клетки уровня `lod − 1`, поэтому кусок уровня `lod` ровно накрывает восемь
//! кусков уровня `lod − 1` (дерево октантов).
//!
//! Почему между кусками одного уровня нет щелей: узлы сетки стоят в целых номерах
//! `(номер узла в мире) · клетка`, поэтому общий узел двух соседей считается одним и тем
//! же выражением, до бита; кусок берёт по клетке запаса с каждой стороны и строит
//! вершины и там, а четырёхугольник ставит только на рёбрах, которые принадлежат ему
//! (первый узел ребра внутри куска). Вершина на стыке у обоих соседей выходит одна и та
//! же, и сетки сходятся точно. Между кусками разных уровней поверхность на стыке лежит
//! чуть по-разному; щель закрывают «юбки» ([`mesh_chunk_skirted`], Тр.2б): край мелкого
//! куска у крупного соседа продолжен внутрь формы.
//!
//! Упрощение (Тр.2в, `ChunkSettings::max_error`) не трогает вершины открытого края
//! куска: они общие с соседом и должны совпасть до бита. Нормали потом считаются по углам
//! треугольников, как у целой формы.
//!
//! Расчёт — производная хранилища файлов ([`ChunkMeshDerive`], Ар.4в): ключ — слова
//! программы, кусок, уровень и настройки; одинаковые куски одной формы считаются один раз,
//! в фоне, на всех ядрах ([`reyvec_assets::Assets::derive_many`]).

use std::sync::Arc;

use glam::{IVec3, Vec3};

use crate::shape_mesh::{Field3, Grid, ShapeMesh, contour};
use crate::shape3d::Program;

/// Как резать форму на куски.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChunkSettings {
    /// Клеток по стороне куска.
    pub cells: u32,
    /// Клетка самого мелкого уровня (метры).
    pub cell: f32,
    /// Кусок дробится на восемь мельче, пока глаз ближе стольких его размеров к нему.
    pub refine: f32,
    /// Уровней всего (0 — самый мелкий, `levels − 1` — самый крупный).
    pub levels: u8,
    /// Упрощение внутри куска (Тр.2в, [`crate::mesh_simplify`]): поверхность не дальше
    /// этого от формы на самом мелком уровне, вдвое больше на каждом следующем (не больше
    /// четверти клетки). Края куска не двигаются. 0 — не упрощать.
    pub max_error: f32,
}

impl Default for ChunkSettings {
    fn default() -> Self {
        Self {
            cells: 32,
            cell: 0.05,
            refine: 1.5,
            levels: 5,
            max_error: 0.0,
        }
    }
}

impl ChunkSettings {
    /// Клетка уровня `lod` (метры).
    pub fn cell_at(&self, lod: u8) -> f32 {
        self.cell * (1u32 << lod.min(31)) as f32
    }

    /// Допуск упрощения на уровне `lod` (метры; 0 — без упрощения).
    pub fn error_at(&self, lod: u8) -> f32 {
        (self.max_error * (1u32 << lod.min(31)) as f32).min(0.25 * self.cell_at(lod))
    }

    /// Сторона куска уровня `lod` (метры).
    pub fn size_at(&self, lod: u8) -> f32 {
        self.cell_at(lod) * self.cells.max(1) as f32
    }
}

/// Кусок: номер куба уровня `lod` (куб `at` занимает `at · размер ..= (at + 1) · размер`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChunkKey {
    pub at: IVec3,
    pub lod: u8,
}

impl ChunkKey {
    pub fn new(at: IVec3, lod: u8) -> Self {
        Self { at, lod }
    }

    /// Коробка куска в мире (наименьший и наибольший углы).
    pub fn bounds(&self, settings: &ChunkSettings) -> (Vec3, Vec3) {
        let size = settings.size_at(self.lod);
        let lo = self.at.as_vec3() * size;
        (lo, lo + Vec3::splat(size))
    }

    /// Восемь кусков уровнем мельче, которые вместе занимают этот.
    pub fn children(&self) -> Option<[ChunkKey; 8]> {
        let lod = self.lod.checked_sub(1)?;
        Some(std::array::from_fn(|i| {
            let o = IVec3::new((i & 1) as i32, ((i >> 1) & 1) as i32, ((i >> 2) & 1) as i32);
            ChunkKey::new(self.at * 2 + o, lod)
        }))
    }

    /// Кусок уровнем крупнее, в котором лежит этот.
    pub fn parent(&self) -> ChunkKey {
        ChunkKey::new(self.at.div_euclid(IVec3::splat(2)), self.lod + 1)
    }
}

/// Сетка куска `key` формы `program` (в координатах формы) или `None`, если поверхность
/// куска не касается.
///
/// Пустой кусок отсекается по одному расстоянию в середине: если до поверхности дальше
/// половины диагонали куска с запасом, считать нечего. Для этого поле формы не должно
/// завышать расстояние (у форм движка так и есть; плавные слияния только занижают).
pub fn mesh_chunk<F: Field3 + ?Sized>(
    program: &F,
    key: ChunkKey,
    settings: &ChunkSettings,
) -> Option<ShapeMesh> {
    mesh_chunk_skirted(program, key, settings, 0)
}

/// Как [`mesh_chunk`], с «нахлёстом» на гранях из маски `skirts` (бит грани —
/// [`face_bit`]): открытые края сетки у этих граней продолжены по самой поверхности формы
/// за грань, в кусок соседа, на полторы его клетки. Грань помечают, когда сосед за ней
/// крупнее ([`coarser_faces`]): у крупного соседа поверхность на стыке лежит чуть иначе,
/// и между сетками остаётся щель; полоса нахлёста ложится поверх неё. Полоса вдоль
/// нормали (обычная «юбка» под поверхность) не годится: луч, идущий по нормали, проходит
/// щель насквозь параллельно ей.
pub fn mesh_chunk_skirted<F: Field3 + ?Sized>(
    program: &F,
    key: ChunkKey,
    settings: &ChunkSettings,
    skirts: u8,
) -> Option<ShapeMesh> {
    let n = settings.cells.max(1) as usize;
    let cell = settings.cell_at(key.lod);
    let (lo, hi) = key.bounds(settings);
    if let Some((blo, bhi)) = program.bounds() {
        let margin = Vec3::splat(2.0 * cell);
        if (lo - margin).cmpgt(bhi).any() || (hi + margin).cmplt(blo).any() {
            return None;
        }
    }
    let center = (lo + hi) * 0.5;
    let reach = (hi - lo).length() * 0.5 + 2.0 * cell;
    if program.distance(center).0.abs() > reach {
        return None;
    }
    // Узлы от −1 до n + 1 (клетка запаса с каждой стороны): вершины клеток на краю нужны
    // четырёхугольникам рёбер куска.
    let start = key.at.as_i64vec3() * n as i64 - 1;
    let grid = Grid {
        origin: Vec3::ZERO,
        base: start.to_array(),
        cell,
        n: [n + 3; 3],
    };
    let values = sample_serial(program, &grid);
    let mut mesh = contour(program, &grid, &values, Some([1, n + 1]));
    let tolerance = settings.error_at(key.lod);
    if tolerance > 0.0 && !mesh.indices.is_empty() {
        let mut locked = vec![false; mesh.positions.len()];
        for (a, b) in open_edges(&mesh) {
            locked[a as usize] = true;
            locked[b as usize] = true;
        }
        crate::mesh_simplify::simplify_locked(&mut mesh, program, tolerance, &locked);
        crate::mesh_simplify::split_normals(&mut mesh, program);
    }
    if skirts != 0 {
        add_skirts(&mut mesh, program, key, settings, skirts);
    }
    (!mesh.indices.is_empty()).then_some(mesh)
}

/// Бит грани куска в маске юбок: ось 0…2 (X, Y, Z), `positive` — сторона больших координат.
pub fn face_bit(axis: usize, positive: bool) -> u8 {
    1 << (axis * 2 + positive as usize)
}

/// Нахлёст: каждое открытое ребро сетки (в одном треугольнике) у помеченной грани
/// продолжается четырёхугольником за грань; новые вершины ставятся на поверхность формы.
fn add_skirts<F: Field3 + ?Sized>(
    mesh: &mut ShapeMesh,
    program: &F,
    key: ChunkKey,
    settings: &ChunkSettings,
    skirts: u8,
) {
    let cell = settings.cell_at(key.lod);
    let reach = 3.0 * cell;
    let h = cell * 0.05;
    let (lo, hi) = key.bounds(settings);
    let open = open_edges(mesh);
    // Куда тянуть край: наружу от ближайшей помеченной грани (у угла — от обеих).
    let away = |p: Vec3| {
        let mut out = Vec3::ZERO;
        for axis in 0..3 {
            if skirts & face_bit(axis, false) != 0 && (p[axis] - lo[axis]).abs() < 1.5 * cell {
                out[axis] = -1.0;
            }
            if skirts & face_bit(axis, true) != 0 && (p[axis] - hi[axis]).abs() < 1.5 * cell {
                out[axis] = 1.0;
            }
        }
        out
    };
    let mut sunk: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for (a, b) in open {
        let (pa, pb) = (mesh.positions[a as usize], mesh.positions[b as usize]);
        let dir = away((pa + pb) * 0.5);
        if dir == Vec3::ZERO {
            continue;
        }
        let [a2, b2] = [a, b].map(|v| {
            *sunk.entry(v).or_insert_with(|| {
                let i = v as usize;
                let mut p = mesh.positions[i] + dir * reach;
                for _ in 0..3 {
                    let g = gradient(program, p, h);
                    p -= g * program.distance(p).0;
                }
                let n = gradient(program, p, h);
                let m = program.distance(p).1;
                mesh.positions.push(p);
                mesh.normals.push(n);
                mesh.materials.push(m);
                (mesh.positions.len() - 1) as u32
            })
        });
        // Ребро a→b уже обходит треугольник сетки: юбка идёт по нему обратно.
        mesh.indices.extend([b, a, a2, b, a2, b2]);
    }
}

/// Открытые рёбра сетки (в одном треугольнике), по обходу этого треугольника. Вершины
/// сравниваются по месту: после деления нормалей у точки на остром ребре несколько
/// номеров, и ребро между копиями — не край.
fn open_edges(mesh: &ShapeMesh) -> Vec<(u32, u32)> {
    let key = |i: u32| mesh.positions[i as usize].to_array().map(f32::to_bits);
    // Ребро по месту концов → (концы по обходу первого треугольника, сколько раз).
    type Uses = std::collections::HashMap<([u32; 3], [u32; 3]), (u32, u32, i32)>;
    let mut uses = Uses::new();
    for t in mesh.indices.chunks_exact(3) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (ka, kb) = (key(a), key(b));
            if ka == kb {
                continue;
            }
            let e = uses.entry((ka.min(kb), ka.max(kb))).or_insert((a, b, 0));
            e.2 += 1;
        }
    }
    let mut open: Vec<(u32, u32)> = uses
        .into_values()
        .filter(|&(_, _, n)| n == 1)
        .map(|(a, b, _)| (a, b))
        .collect();
    open.sort_unstable();
    open
}

/// Единичный наклон поля в точке (нормаль).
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
        .try_normalize()
        .unwrap_or(Vec3::Y)
}

/// Маски юбок для набора кусков без перекрытий (как из [`chunks_for_view`]): грань
/// помечена, если за ней кусок уровнем крупнее. Мелкий сосед ставит юбку сам, у соседа
/// того же уровня щели нет.
pub fn coarser_faces(keys: &[ChunkKey]) -> std::collections::HashMap<ChunkKey, u8> {
    let set: std::collections::HashSet<ChunkKey> = keys.iter().copied().collect();
    let top = keys.iter().map(|k| k.lod).max().unwrap_or(0);
    keys.iter()
        .map(|&key| {
            let mut mask = 0u8;
            for axis in 0..3 {
                for positive in [false, true] {
                    let mut step = IVec3::ZERO;
                    step[axis] = if positive { 1 } else { -1 };
                    let mut up = ChunkKey::new(key.at + step, key.lod);
                    while up.lod < top {
                        up = up.parent();
                        if set.contains(&up) {
                            mask |= face_bit(axis, positive);
                            break;
                        }
                    }
                }
            }
            (key, mask)
        })
        .collect()
}

/// Расстояния во всех узлах, в одном потоке: куски и так считаются на всех ядрах сразу.
fn sample_serial<F: Field3 + ?Sized>(program: &F, grid: &Grid) -> Vec<f32> {
    let [nx, ny, nz] = grid.n;
    let mut values = Vec::with_capacity(nx * ny * nz);
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                values.push(program.distance(grid.point(x, y, z)).0);
            }
        }
    }
    debug_assert_eq!(values.len(), grid.index(nx - 1, ny - 1, nz - 1) + 1);
    values
}

/// Все куски уровня `lod`, задевающие коробку `lo..hi`.
pub fn chunks_in_box(lo: Vec3, hi: Vec3, lod: u8, settings: &ChunkSettings) -> Vec<ChunkKey> {
    let size = settings.size_at(lod);
    let a = (lo / size).floor().as_ivec3();
    let b = (hi / size).ceil().as_ivec3() - 1;
    let mut out = Vec::new();
    for z in a.z..=b.z {
        for y in a.y..=b.y {
            for x in a.x..=b.x {
                out.push(ChunkKey::new(IVec3::new(x, y, z), lod));
            }
        }
    }
    out
}

/// Куски для взгляда из `eye` на коробку формы `lo..hi`: начиная с самых крупных, кусок
/// делится на восемь мельче, пока глаз ближе `refine` его размеров. Куски не
/// перекрываются и вместе накрывают коробку; рядом с глазом — мелкие, вдали — крупные.
pub fn chunks_for_view(lo: Vec3, hi: Vec3, eye: Vec3, settings: &ChunkSettings) -> Vec<ChunkKey> {
    let top = settings.levels.max(1) - 1;
    let mut out = Vec::new();
    let mut stack = chunks_in_box(lo, hi, top, settings);
    while let Some(key) = stack.pop() {
        let (clo, chi) = key.bounds(settings);
        let gap = (clo - eye).max(eye - chi).max(Vec3::ZERO).length();
        let near = gap < settings.refine * settings.size_at(key.lod);
        match key.children() {
            Some(kids) if near => stack.extend(kids.into_iter().filter(|k| {
                let (klo, khi) = k.bounds(settings);
                klo.cmplt(hi).all() && khi.cmpgt(lo).all()
            })),
            _ => out.push(key),
        }
    }
    out.sort_by_key(|k| (k.lod, k.at.to_array()));
    out
}

/// Задача на сетку одного куска: форма и кусок.
#[derive(Clone, Debug)]
pub struct ChunkJob {
    pub program: Arc<Program>,
    pub key: ChunkKey,
    /// Грани с юбками ([`coarser_faces`]).
    pub skirts: u8,
}

/// Сетка куска как производная хранилища файлов (Ар.4в). Ключ — стабильный хэш слов
/// программы, куска, уровня и настроек: тот же кусок той же формы — один расчёт, в любой
/// сцене и после перезагрузки. Выкопали яму — у формы новые слова, и старые куски просто
/// перестают спрашиваться (хранилище их забудет).
#[derive(Clone, Copy, Debug)]
pub struct ChunkMeshDerive(pub ChunkSettings);

impl reyvec_assets::Derive for ChunkMeshDerive {
    type Input = ChunkJob;
    type Out = ShapeMesh;

    fn key(&self, job: &ChunkJob) -> u64 {
        let s = &self.0;
        reyvec_assets::stable_hash_of(&(
            "сетка куска",
            &job.program.words,
            job.key.at.to_array(),
            job.key.lod,
            job.skirts,
            s.cells,
            s.cell.to_bits(),
            s.max_error.to_bits(),
        ))
    }

    fn derive(&self, job: &ChunkJob) -> Option<ShapeMesh> {
        mesh_chunk_skirted(&*job.program, job.key, &self.0, job.skirts)
    }
}

#[cfg(test)]
mod tests;
