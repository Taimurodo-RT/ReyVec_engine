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
//! же, и сетки сходятся точно. Между кусками разных уровней щели пока бывают: их закроет
//! следующий шаг (переходные полосы).
//!
//! Упрощения сетки у кусков нет: оно двигало бы вершины на стыке по-разному у соседей.
//! Крупнее вдали — за счёт уровней.
//!
//! Расчёт — производная хранилища файлов ([`ChunkMeshDerive`], Ар.4в): ключ — слова
//! программы, кусок, уровень и настройки; одинаковые куски одной формы считаются один раз,
//! в фоне, на всех ядрах ([`reyvec_assets::Assets::derive_many`]).

use std::sync::Arc;

use glam::{IVec3, Vec3};

use crate::shape_mesh::{Grid, ShapeMesh, contour};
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
}

impl Default for ChunkSettings {
    fn default() -> Self {
        Self {
            cells: 32,
            cell: 0.05,
            refine: 1.5,
            levels: 5,
        }
    }
}

impl ChunkSettings {
    /// Клетка уровня `lod` (метры).
    pub fn cell_at(&self, lod: u8) -> f32 {
        self.cell * (1u32 << lod.min(31)) as f32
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
pub fn mesh_chunk(program: &Program, key: ChunkKey, settings: &ChunkSettings) -> Option<ShapeMesh> {
    let n = settings.cells.max(1) as usize;
    let cell = settings.cell_at(key.lod);
    let (lo, hi) = key.bounds(settings);
    if let Some((blo, bhi)) = program.bounds_box {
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
    let mesh = contour(program, &grid, &values, Some([1, n + 1]));
    (!mesh.indices.is_empty()).then_some(mesh)
}

/// Расстояния во всех узлах, в одном потоке: куски и так считаются на всех ядрах сразу.
fn sample_serial(program: &Program, grid: &Grid) -> Vec<f32> {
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
            s.cells,
            s.cell.to_bits(),
        ))
    }

    fn derive(&self, job: &ChunkJob) -> Option<ShapeMesh> {
        mesh_chunk(&job.program, job.key, &self.0)
    }
}

#[cfg(test)]
mod tests;
