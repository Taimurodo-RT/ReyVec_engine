//! Объёмное поле копаемой земли (Тр.3, план «больше треугольников»): земля не только
//! карта высот с вырезами, а поле расстояний в каждой точке объёма, и в него можно
//! копать ямы, пещеры и насыпать холмы — как в формы SDF.
//!
//! Поле задано в узлах ровной решётки с шагом `cell`. Пока землю не трогали, значение в
//! узле берётся из **начального поля** (карта высот с вырезами, [`TerrainVolume::from_height`],
//! или любая функция) — памяти это не стоит. Правка «записывает» узлы: кирпич 8 × 8 × 8
//! узлов вокруг правки один раз заполняется из начального поля, дальше хранит свои
//! значения. Так большая земля стоит памяти только там, где её копали.
//!
//! Между узлами — трилинейная выборка. Яма — `max(поле, −шар)`, насыпь —
//! `min(поле, шар)`: как вычитание и объединение форм. Правка отвечает коробкой, в
//! которой поле изменилось, — по ней пересобираются задетые куски сетки и физики.
//!
//! Сетку строит тот же «двойной контур» кусками, что и у форм (`reyvec-sdf`,
//! `chunk_mesh`): сцена (`reyvec-space`) даёт ему это поле через `Field3`.

use std::collections::HashMap;
use std::sync::Arc;

use crate::HeightMap;

/// Узлов по стороне кирпича.
pub const BRICK: i64 = 8;
const BRICK_NODES: usize = (BRICK * BRICK * BRICK) as usize;

/// Начальное поле: расстояние до поверхности (минус — внутри земли) и материал в точке.
pub type BaseField = dyn Fn([f32; 3]) -> (f32, u8) + Send + Sync;

/// Записанный кирпич: значения и материалы его узлов (x быстрее всех, потом y, потом z).
#[derive(Clone)]
struct Brick {
    distance: Vec<f32>,
    material: Vec<u8>,
}

/// Объёмное поле земли.
pub struct TerrainVolume {
    cell: f32,
    base: Arc<BaseField>,
    bricks: HashMap<[i64; 3], Brick>,
}

impl std::fmt::Debug for TerrainVolume {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerrainVolume")
            .field("cell", &self.cell)
            .field("bricks", &self.bricks.len())
            .finish()
    }
}

/// Коробка мира (наименьший и наибольший углы).
pub type Box3 = ([f32; 3], [f32; 3]);

impl TerrainVolume {
    /// Поле с шагом `cell` (метры) над начальным полем `base`.
    pub fn new(cell: f32, base: Arc<BaseField>) -> Self {
        Self {
            cell: cell.max(1e-3),
            base,
            bricks: HashMap::new(),
        }
    }

    /// Поле над картой высот с её вырезами: над землёй расстояние по вертикали, сжатое
    /// на наклоне (`(y − высота) · nʸ` — не больше настоящего расстояния до плоскости
    /// склона), вырезы вычитаются. Материал — правило материала карты в этом месте.
    pub fn from_height(map: Arc<HeightMap>, cell: f32) -> Self {
        let base = move |p: [f32; 3]| {
            let h = map.height(p[0], p[2]);
            let ny = map.normal(p[0], p[2])[1].max(0.05);
            let ground = (p[1] - h) * ny;
            let cut = crate::cut::cuts_distance(map.cuts(), p);
            let d = ground.max(-cut);
            (d, map.layer(p[0], p[2]).min(255) as u8)
        };
        Self::new(cell, Arc::new(base))
    }

    /// Шаг решётки (метры).
    pub fn cell(&self) -> f32 {
        self.cell
    }

    /// Записанных кирпичей (память: по 2,5 КБ).
    pub fn bricks(&self) -> usize {
        self.bricks.len()
    }

    fn node_point(&self, n: [i64; 3]) -> [f32; 3] {
        n.map(|k| k as f32 * self.cell)
    }

    fn split(n: [i64; 3]) -> ([i64; 3], usize) {
        let b = n.map(|k| k.div_euclid(BRICK));
        let [x, y, z] = n.map(|k| k.rem_euclid(BRICK) as usize);
        (b, x + BRICK as usize * (y + BRICK as usize * z))
    }

    /// Значение и материал в узле `n` (узел `n` стоит в `n · cell`).
    pub fn node(&self, n: [i64; 3]) -> (f32, u8) {
        let (b, i) = Self::split(n);
        match self.bricks.get(&b) {
            Some(brick) => (brick.distance[i], brick.material[i]),
            None => (self.base)(self.node_point(n)),
        }
    }

    /// Расстояние (трилинейно по восьми узлам вокруг) и материал ближайшего узла.
    pub fn distance(&self, p: [f32; 3]) -> (f32, u8) {
        let f = p.map(|v| v / self.cell);
        let n0 = f.map(|v| v.floor() as i64);
        let t = [0, 1, 2].map(|k| f[k] - n0[k] as f32);
        let mut d = 0.0;
        for corner in 0..8 {
            let o = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
            let w: f32 = (0..3)
                .map(|k| if o[k] == 1 { t[k] } else { 1.0 - t[k] })
                .product();
            if w == 0.0 {
                continue;
            }
            let n = [0, 1, 2].map(|k| n0[k] + o[k] as i64);
            d += w * self.node(n).0;
        }
        let nearest = [0, 1, 2].map(|k| n0[k] + (t[k] >= 0.5) as i64);
        (d, self.node(nearest).1)
    }

    /// Выкопать шар: внутри него земли больше нет. Ответ — коробка, где поле изменилось
    /// (`None` — ничего не изменилось).
    pub fn dig(&mut self, center: [f32; 3], radius: f32) -> Option<Box3> {
        self.edit(center, radius, |v, m, s| (v.max(-s), m))
    }

    /// Насыпать шар из материала `material`.
    pub fn fill(&mut self, center: [f32; 3], radius: f32, material: u8) -> Option<Box3> {
        self.edit(
            center,
            radius,
            move |v, m, s| {
                if s < v { (s, material) } else { (v, m) }
            },
        )
    }

    /// Правка узлов около шара: `apply(значение, материал, расстояние до шара)`.
    fn edit(
        &mut self,
        center: [f32; 3],
        radius: f32,
        apply: impl Fn(f32, u8, f32) -> (f32, u8),
    ) -> Option<Box3> {
        let radius = radius.max(0.0);
        // Узлы, у которых правка может сменить значение: поле меняется только там, где
        // расстояние до шара меньше модуля прежнего значения, а за шаром на пару клеток
        // это уже не видно сетке.
        let reach = radius + 2.0 * self.cell;
        let lo = center.map(|c| ((c - reach) / self.cell).floor() as i64);
        let hi = center.map(|c| ((c + reach) / self.cell).ceil() as i64);
        let mut changed = false;
        let mut box_lo = [f32::MAX; 3];
        let mut box_hi = [f32::MIN; 3];
        for z in lo[2]..=hi[2] {
            for y in lo[1]..=hi[1] {
                for x in lo[0]..=hi[0] {
                    let n = [x, y, z];
                    let p = self.node_point(n);
                    let s = (0..3)
                        .map(|k| (p[k] - center[k]).powi(2))
                        .sum::<f32>()
                        .sqrt()
                        - radius;
                    let (v, m) = self.node(n);
                    let (nv, nm) = apply(v, m, s);
                    if nv == v && nm == m {
                        continue;
                    }
                    self.write(n, nv, nm);
                    changed = true;
                    for k in 0..3 {
                        box_lo[k] = box_lo[k].min(p[k] - self.cell);
                        box_hi[k] = box_hi[k].max(p[k] + self.cell);
                    }
                }
            }
        }
        changed.then_some((box_lo, box_hi))
    }

    fn write(&mut self, n: [i64; 3], distance: f32, material: u8) {
        let (b, i) = Self::split(n);
        let cell = self.cell;
        let base = self.base.clone();
        let brick = self.bricks.entry(b).or_insert_with(|| {
            let mut brick = Brick {
                distance: Vec::with_capacity(BRICK_NODES),
                material: Vec::with_capacity(BRICK_NODES),
            };
            for z in 0..BRICK {
                for y in 0..BRICK {
                    for x in 0..BRICK {
                        let p = [b[0] * BRICK + x, b[1] * BRICK + y, b[2] * BRICK + z]
                            .map(|k| k as f32 * cell);
                        let (d, m) = base(p);
                        brick.distance.push(d);
                        brick.material.push(m);
                    }
                }
            }
            brick
        });
        brick.distance[i] = distance;
        brick.material[i] = material;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat() -> TerrainVolume {
        TerrainVolume::new(0.1, Arc::new(|p: [f32; 3]| (p[1], 1)))
    }

    #[test]
    fn untouched_volume_follows_the_base_field() {
        let v = flat();
        for p in [[0.03, 0.27, -1.4], [5.0, -2.0, 3.3], [0.0, 0.0, 0.0]] {
            assert!((v.distance(p).0 - p[1]).abs() < 1e-5, "{p:?}");
        }
        assert_eq!(v.bricks(), 0);
    }

    #[test]
    fn dig_makes_a_hole_and_reports_its_box() {
        let mut v = flat();
        let (lo, hi) = v.dig([1.0, 0.0, 1.0], 0.5).expect("яма меняет поле");
        assert!(v.distance([1.0, -0.3, 1.0]).0 > 0.0, "в яме пусто");
        assert!(v.distance([1.0, -0.6, 1.0]).0 < 0.0, "под ямой земля");
        assert!(
            v.distance([2.5, -0.1, 1.0]).0 < 0.0,
            "рядом земля не тронута"
        );
        assert!(lo[0] <= 0.5 && hi[0] >= 1.5 && lo[1] <= -0.5 && hi[1] <= 0.5);
        assert!(v.bricks() > 0);
        // Вторая такая же яма ничего не меняет.
        assert!(v.dig([1.0, 0.0, 1.0], 0.5).is_none());
    }

    #[test]
    fn fill_adds_ground_with_its_material() {
        let mut v = flat();
        v.fill([0.0, 0.5, 0.0], 0.4, 7).expect("насыпь меняет поле");
        let (d, m) = v.distance([0.0, 0.7, 0.0]);
        assert!(d < 0.0, "внутри насыпи земля");
        assert_eq!(m, 7);
        assert_eq!(v.distance([3.0, -0.5, 0.0]).1, 1, "вдали прежний материал");
    }

    #[test]
    fn height_map_base_matches_the_map() {
        let desc = crate::HeightDesc {
            at: None,
            chunks: [1, 1],
            step: 0.5,
            shape: crate::HeightShape::Flat { height: 0.0 },
        };
        let mut map = HeightMap::new(&desc, Vec::new()).unwrap();
        map.fill(|x, z| 0.1 * x + 0.05 * z);
        let map = Arc::new(map);
        let v = TerrainVolume::from_height(map.clone(), 0.25);
        let [ox, oz] = map.origin();
        for (x, z) in [(3.0, 4.0), (10.5, 2.25), (7.0, 7.0)] {
            let (x, z) = (ox + x, oz + z);
            let h = map.height(x, z);
            assert!(v.distance([x, h + 0.5, z]).0 > 0.0);
            assert!(v.distance([x, h - 0.5, z]).0 < 0.0);
        }
    }
}
