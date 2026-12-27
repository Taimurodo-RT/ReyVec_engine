//! Карта высот 3D (10.13): земля «классических» уровней — холмы, долины, горы. Высоты
//! хранятся кусками по [`POINTS`] × [`POINTS`] точек с шагом `step` (обычно 0,5 м, кусок —
//! 64 м). Материал точки — по правилам «наклон и высота» ([`LayerRule`]) или по маске,
//! нарисованной кистью ([`HeightMap::paint`]). Плоскость земли — `x` и `z`, высота — `y`.
//!
//! Рисует землю видеокарта (10.14 — лучом по карте высот, 10.15 — треугольниками);
//! здесь — данные, вопрос «какая высота в точке», правка с пометкой изменённых кусков
//! и грубая сетка треугольников ([`HeightMap::mesh`]), которой земля видна до 10.14.

use crate::noise::value_noise_2d;
use serde::Deserialize;

/// Точек на сторону куска.
pub const POINTS: usize = 128;

/// Карта высот в файле: угол с наименьшими `x`, `z`, сколько кусков по `x` и `z`, шаг
/// между точками (м) и чем заполнить.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeightDesc {
    /// Угол земли (x, z). Без поля — земля стоит серединой на (0, 0).
    #[serde(default)]
    pub at: Option<[f32; 2]>,
    /// Кусков по x и по z.
    pub chunks: [u32; 2],
    /// Шаг между точками, м.
    #[serde(default = "half")]
    pub step: f32,
    pub shape: HeightShape,
}

fn half() -> f32 {
    0.5
}

/// Чем заполнить карту высот.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum HeightShape {
    /// Ровно на высоте `height`.
    Flat { height: f32 },
    /// Холмы шумом: `base` — высота низин, `height` — сколько выше вершины, `scale` —
    /// ширина холма (м), `octaves` — слоёв мелочи (каждый вдвое мельче и вдвое ниже),
    /// `sharp` — степень: больше 1 — низины шире и ровнее, вершины острее.
    Noise {
        seed: u32,
        #[serde(default)]
        base: f32,
        height: f32,
        #[serde(default = "scale")]
        scale: f32,
        #[serde(default = "octaves")]
        octaves: u32,
        #[serde(default = "sharp")]
        sharp: f32,
    },
    /// Земля по рецепту генератора «местность» (Фб.8): `model` — имя рецепта, как у
    /// `Use` (`"местность/остров"` → `models/местность/остров.rrecipe`). Высоты ставит
    /// сцена ([`HeightMap::fill`]): сама карта рецептов не читает и начинает ровной.
    Recipe { model: String },
}

fn scale() -> f32 {
    60.0
}

fn octaves() -> u32 {
    5
}

fn sharp() -> f32 {
    1.6
}

/// Правило материала: точка берёт первое правило, которому подходит (высота от `above`
/// до `below`, наклон в градусах от `slope[0]` до `slope[1]`). Не подошло ни одно —
/// последнее.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerRule {
    pub above: f32,
    pub below: f32,
    pub slope: [f32; 2],
}

impl Default for LayerRule {
    fn default() -> Self {
        Self {
            above: f32::NEG_INFINITY,
            below: f32::INFINITY,
            slope: [0.0, 90.0],
        }
    }
}

/// Часть сетки треугольников одного материала: треугольники в мире и нормали их вершин.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerrainPart {
    pub layer: usize,
    pub triangles: Vec<[[f32; 3]; 3]>,
    pub normals: Vec<[[f32; 3]; 3]>,
}

/// Карта высот: куски по [`POINTS`] × [`POINTS`] точек, у каждой высота и маска
/// материала (0 — по правилам, `k` — правило `k − 1`).
#[derive(Clone, Debug, PartialEq)]
pub struct HeightMap {
    origin: [f32; 2],
    step: f32,
    chunks: [usize; 2],
    heights: Vec<Vec<f32>>,
    mask: Vec<Vec<u8>>,
    rules: Vec<LayerRule>,
    dirty: Vec<bool>,
    /// Вырезы (10.18): пустоты в земле под картой высот.
    cuts: Vec<crate::Cut>,
}

/// Больше кусков на сторону не бывает (64 × 64 куска по 64 м — 4 км).
const MAX_CHUNKS: u32 = 64;

impl HeightMap {
    pub fn new(desc: &HeightDesc, rules: Vec<LayerRule>) -> Result<Self, String> {
        let [cx, cz] = desc.chunks;
        if cx == 0 || cz == 0 || cx > MAX_CHUNKS || cz > MAX_CHUNKS {
            return Err(format!(
                "кусков земли {cx} × {cz}: нужно от 1 до {MAX_CHUNKS} по каждой стороне"
            ));
        }
        if !(desc.step.is_finite() && desc.step > 0.0) {
            return Err(format!("шаг земли {}: нужен больше нуля", desc.step));
        }
        let chunks = [cx as usize, cz as usize];
        let size = [
            chunks[0] as f32 * POINTS as f32 * desc.step,
            chunks[1] as f32 * POINTS as f32 * desc.step,
        ];
        let origin = desc.at.unwrap_or([-size[0] * 0.5, -size[1] * 0.5]);
        let count = chunks[0] * chunks[1];
        let mut map = Self {
            origin,
            step: desc.step,
            chunks,
            heights: vec![vec![0.0; POINTS * POINTS]; count],
            mask: vec![vec![0; POINTS * POINTS]; count],
            rules,
            dirty: vec![true; count],
            cuts: Vec::new(),
        };
        let [w, h] = map.points();
        for gj in 0..h {
            for gi in 0..w {
                let [x, z] = map.point_xz(gi, gj);
                let y = match desc.shape {
                    HeightShape::Flat { height } => height,
                    HeightShape::Recipe { .. } => 0.0,
                    HeightShape::Noise {
                        seed,
                        base,
                        height,
                        scale,
                        octaves,
                        sharp,
                    } => base + height * fbm(seed, x, z, scale.max(1e-3), octaves, sharp),
                };
                map.set_point(gi, gj, y);
            }
        }
        Ok(map)
    }

    /// Высота каждой точки по формуле `height(x, z)` (земля по рецепту, Фб.8).
    pub fn fill(&mut self, height: impl Fn(f32, f32) -> f32) {
        let [w, h] = self.points();
        for gj in 0..h {
            for gi in 0..w {
                let [x, z] = self.point_xz(gi, gj);
                self.set_point(gi, gj, height(x, z));
            }
        }
    }

    /// Точек по x и по z на всю карту.
    pub fn points(&self) -> [usize; 2] {
        [self.chunks[0] * POINTS, self.chunks[1] * POINTS]
    }

    pub fn chunks(&self) -> [usize; 2] {
        self.chunks
    }

    pub fn step(&self) -> f32 {
        self.step
    }

    /// Угол карты (наименьшие x, z).
    pub fn origin(&self) -> [f32; 2] {
        self.origin
    }

    /// Размер карты по x и z, м (от первой точки до последней плюс шаг).
    pub fn size(&self) -> [f32; 2] {
        let [w, h] = self.points();
        [w as f32 * self.step, h as f32 * self.step]
    }

    pub fn point_xz(&self, gi: usize, gj: usize) -> [f32; 2] {
        [
            self.origin[0] + gi as f32 * self.step,
            self.origin[1] + gj as f32 * self.step,
        ]
    }

    fn index(&self, gi: usize, gj: usize) -> (usize, usize) {
        let (ci, cj) = (gi / POINTS, gj / POINTS);
        (
            cj * self.chunks[0] + ci,
            (gj % POINTS) * POINTS + gi % POINTS,
        )
    }

    /// Высота точки сетки (за краем — ближняя точка края).
    pub fn point(&self, gi: isize, gj: isize) -> f32 {
        let [w, h] = self.points();
        let gi = gi.clamp(0, w as isize - 1) as usize;
        let gj = gj.clamp(0, h as isize - 1) as usize;
        let (c, k) = self.index(gi, gj);
        self.heights[c][k]
    }

    /// Ставит высоту точки и помечает её кусок (и соседний, если точка на краю куска:
    /// треугольники между кусками берут точки обоих).
    pub fn set_point(&mut self, gi: usize, gj: usize, y: f32) {
        let [w, h] = self.points();
        if gi >= w || gj >= h {
            return;
        }
        let (c, k) = self.index(gi, gj);
        self.heights[c][k] = y;
        self.mark(gi, gj);
    }

    fn mark(&mut self, gi: usize, gj: usize) {
        let (ci, cj) = (gi / POINTS, gj / POINTS);
        for (di, dj) in [(0, 0), (-1, 0), (0, -1), (-1, -1)] {
            let (i, j) = (ci as isize + di, cj as isize + dj);
            // Сосед слева или снизу задет, только если точка — первая в своём куске.
            if (di < 0 && !gi.is_multiple_of(POINTS)) || (dj < 0 && !gj.is_multiple_of(POINTS)) {
                continue;
            }
            if i >= 0 && j >= 0 {
                self.dirty[j as usize * self.chunks[0] + i as usize] = true;
            }
        }
    }

    /// Высота земли над (x, z) (между точками — по треугольникам ячейки, как в сетке).
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let fx = (x - self.origin[0]) / self.step;
        let fz = (z - self.origin[1]) / self.step;
        let (i, j) = (fx.floor(), fz.floor());
        let (tx, tz) = (fx - i, fz - j);
        let (i, j) = (i as isize, j as isize);
        let a = self.point(i, j);
        let b = self.point(i + 1, j);
        let c = self.point(i, j + 1);
        let d = self.point(i + 1, j + 1);
        // Ячейка делится диагональю (i, j)–(i+1, j+1).
        if tx >= tz {
            a + (b - a) * tx + (d - b) * tz
        } else {
            a + (c - a) * tz + (d - c) * tx
        }
    }

    /// Нормаль земли над (x, z) (по соседним точкам, плавная).
    pub fn normal(&self, x: f32, z: f32) -> [f32; 3] {
        let s = self.step;
        let dx = self.height(x + s, z) - self.height(x - s, z);
        let dz = self.height(x, z + s) - self.height(x, z - s);
        normalize([-dx, 2.0 * s, -dz])
    }

    fn point_normal(&self, gi: isize, gj: isize) -> [f32; 3] {
        let s = self.step;
        let dx = self.point(gi + 1, gj) - self.point(gi - 1, gj);
        let dz = self.point(gi, gj + 1) - self.point(gi, gj - 1);
        normalize([-dx, 2.0 * s, -dz])
    }

    /// Наклон в градусах над (x, z): 0 — ровно, 90 — стена.
    pub fn slope(&self, x: f32, z: f32) -> f32 {
        self.normal(x, z)[1].clamp(-1.0, 1.0).acos().to_degrees()
    }

    /// Номер правила материала над (x, z): маска кисти, иначе первое подходящее правило.
    pub fn layer(&self, x: f32, z: f32) -> usize {
        let gi = ((x - self.origin[0]) / self.step).round() as isize;
        let gj = ((z - self.origin[1]) / self.step).round() as isize;
        let [w, h] = self.points();
        if gi >= 0 && gj >= 0 && (gi as usize) < w && (gj as usize) < h {
            let (c, k) = self.index(gi as usize, gj as usize);
            let m = self.mask[c][k];
            if m > 0 {
                return usize::from(m - 1);
            }
        }
        self.rule_at(self.height(x, z), self.slope(x, z))
    }

    fn rule_at(&self, y: f32, slope: f32) -> usize {
        self.rules
            .iter()
            .position(|r| y >= r.above && y < r.below && slope >= r.slope[0] && slope <= r.slope[1])
            .unwrap_or(self.rules.len().saturating_sub(1))
    }

    /// Кисть материала: точки ближе `radius` к (x, z) берут правило `layer` (`None` —
    /// снова по правилам). Возвращает, сколько точек изменилось.
    pub fn paint(&mut self, x: f32, z: f32, radius: f32, layer: Option<usize>) -> usize {
        let m = layer.map_or(0, |l| (l.min(254) + 1) as u8);
        let mut changed = 0;
        for (gi, gj) in self.points_near(x, z, radius) {
            let (c, k) = self.index(gi, gj);
            if self.mask[c][k] != m {
                self.mask[c][k] = m;
                self.mark(gi, gj);
                changed += 1;
            }
        }
        changed
    }

    /// Материал одной точки: правило `layer` (`None` — снова по правилам).
    pub fn set_layer(&mut self, gi: usize, gj: usize, layer: Option<usize>) {
        let [w, h] = self.points();
        if gi >= w || gj >= h {
            return;
        }
        let m = layer.map_or(0, |l| (l.min(254) + 1) as u8);
        let (c, k) = self.index(gi, gj);
        if self.mask[c][k] != m {
            self.mask[c][k] = m;
            self.mark(gi, gj);
        }
    }

    /// Точки сетки ближе `radius` к (x, z).
    pub(crate) fn points_near(&self, x: f32, z: f32, radius: f32) -> Vec<(usize, usize)> {
        let [w, h] = self.points();
        let r = radius.max(0.0);
        let lo = |v: f32, o: f32| (((v - r - o) / self.step).floor().max(0.0)) as usize;
        let hi = |v: f32, o: f32, n: usize| {
            ((((v + r - o) / self.step).ceil().max(0.0)) as usize).min(n.saturating_sub(1))
        };
        let mut out = Vec::new();
        for gj in lo(z, self.origin[1])..=hi(z, self.origin[1], h) {
            for gi in lo(x, self.origin[0])..=hi(x, self.origin[0], w) {
                let [px, pz] = self.point_xz(gi, gj);
                if (px - x).powi(2) + (pz - z).powi(2) <= r * r {
                    out.push((gi, gj));
                }
            }
        }
        out
    }

    /// Добавляет вырез (10.18) и помечает куски под его коробкой.
    pub fn add_cut(&mut self, cut: crate::Cut) -> Result<(), String> {
        if !cut.is_valid() {
            return Err(format!(
                "вырез {cut:?}: числа должны быть конечными, размеры больше нуля"
            ));
        }
        if self.cuts.len() >= crate::cut::MAX_CUTS {
            return Err(format!("вырезов больше {}", crate::cut::MAX_CUTS));
        }
        self.cuts.push(cut);
        let (lo, hi) = cut.bounds();
        for c in self.chunks_under(lo, hi) {
            self.dirty[c] = true;
        }
        Ok(())
    }

    /// Вырезы по порядку.
    pub fn cuts(&self) -> &[crate::Cut] {
        &self.cuts
    }

    /// Куски, задетые коробкой (по x и z) — с соседями слева и снизу, у которых ячейки
    /// на стыке.
    pub fn chunks_under(&self, lo: [f32; 3], hi: [f32; 3]) -> Vec<usize> {
        let size = POINTS as f32 * self.step;
        let range = |a: f32, b: f32, o: f32, n: usize| {
            let first = ((a - o) / size - 1.0 / POINTS as f32).floor().max(0.0) as usize;
            let last = ((b - o) / size).floor().max(0.0) as usize;
            (first.min(n), last.min(n.saturating_sub(1)))
        };
        let (i0, i1) = range(lo[0], hi[0], self.origin[0], self.chunks[0]);
        let (j0, j1) = range(lo[2], hi[2], self.origin[1], self.chunks[1]);
        let mut out = Vec::new();
        for j in j0..=j1 {
            for i in i0..=i1 {
                if i < self.chunks[0] && j < self.chunks[1] {
                    out.push(j * self.chunks[0] + i);
                }
            }
        }
        out
    }

    /// Земля ли в точке: ниже карты высот и не в вырезе.
    pub fn solid(&self, p: [f32; 3]) -> bool {
        p[1] <= self.height(p[0], p[2]) && crate::cut::cuts_distance(&self.cuts, p) >= 0.0
    }

    /// Изменённые с прошлого вопроса куски (номер `cz · chunks_x + cx`); пометки
    /// снимаются.
    pub fn take_dirty(&mut self) -> Vec<usize> {
        let out = (0..self.dirty.len()).filter(|&c| self.dirty[c]).collect();
        self.dirty.iter_mut().for_each(|d| *d = false);
        out
    }

    /// Шаг сетки в точках, при котором грубая сетка всей карты не больше `max`
    /// треугольников.
    pub fn stride_for(&self, max: usize) -> usize {
        let [w, h] = self.points();
        let mut s = 1;
        while (w / s) * (h / s) * 2 > max.max(2) {
            s *= 2;
        }
        s
    }

    /// Сетка треугольников всей карты через каждые `stride` точек, части по материалам
    /// (материал треугольника — в его середине), нормали вершин плавные.
    pub fn mesh(&self, stride: usize) -> Vec<TerrainPart> {
        let s = stride.max(1);
        let [w, h] = self.points();
        let (nx, nz) = ((w - 1) / s, (h - 1) / s);
        let vertex = |i: usize, j: usize| {
            let (gi, gj) = ((i * s) as isize, (j * s) as isize);
            let [x, z] = self.point_xz(i * s, j * s);
            ([x, self.point(gi, gj), z], self.point_normal(gi, gj))
        };
        let mut parts: Vec<TerrainPart> = Vec::new();
        for j in 0..nz {
            for i in 0..nx {
                let a = vertex(i, j);
                let b = vertex(i + 1, j);
                let c = vertex(i, j + 1);
                let d = vertex(i + 1, j + 1);
                // Та же диагональ, что в [`Self::height`]; обход — против часовой сверху.
                for t in [[a, d, b], [a, c, d]] {
                    let mid = [
                        (t[0].0[0] + t[1].0[0] + t[2].0[0]) / 3.0,
                        (t[0].0[2] + t[1].0[2] + t[2].0[2]) / 3.0,
                    ];
                    let layer = self.layer(mid[0], mid[1]);
                    let part = match parts.iter().position(|p| p.layer == layer) {
                        Some(p) => p,
                        None => {
                            parts.push(TerrainPart {
                                layer,
                                ..TerrainPart::default()
                            });
                            parts.len() - 1
                        }
                    };
                    parts[part].triangles.push(t.map(|v| v.0));
                    parts[part].normals.push(t.map(|v| v.1));
                }
            }
        }
        parts.sort_by_key(|p| p.layer);
        parts
    }

    /// Высоты куска (cx, cz) для физики (10.16): его точки и первая строка и столбец
    /// следующего куска (ячейки между кусками — в этом), строками по z. Ответ — высоты,
    /// точек по x и z, середина (x, z) и размер (x, z) в метрах.
    pub fn chunk_field(&self, cx: usize, cz: usize) -> (Vec<f32>, [usize; 2], [f32; 2], [f32; 2]) {
        let [w, h] = self.points();
        let (i0, j0) = (cx * POINTS, cz * POINTS);
        let nx = (POINTS + 1).min(w.saturating_sub(i0));
        let nz = (POINTS + 1).min(h.saturating_sub(j0));
        let mut heights = Vec::with_capacity(nx * nz);
        for j in 0..nz {
            for i in 0..nx {
                heights.push(self.point((i0 + i) as isize, (j0 + j) as isize));
            }
        }
        let size = [
            (nx.max(2) - 1) as f32 * self.step,
            (nz.max(2) - 1) as f32 * self.step,
        ];
        let [x0, z0] = self.point_xz(i0, j0);
        (
            heights,
            [nx, nz],
            [x0 + size[0] * 0.5, z0 + size[1] * 0.5],
            size,
        )
    }

    /// Маска точки сетки: 0 — материал по правилам, `k` — правило `k − 1`.
    pub fn mask(&self, gi: usize, gj: usize) -> u8 {
        let [w, h] = self.points();
        if gi >= w || gj >= h {
            return 0;
        }
        let (c, k) = self.index(gi, gj);
        self.mask[c][k]
    }

    /// Правила материала по порядку.
    pub fn rules(&self) -> &[LayerRule] {
        &self.rules
    }

    /// Наименьшая и наибольшая высота карты.
    pub fn range(&self) -> [f32; 2] {
        self.heights
            .iter()
            .flatten()
            .fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], &y| {
                [lo.min(y), hi.max(y)]
            })
    }
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 {
        v.map(|c| c / l)
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Слои шума от 0 до 1: первый шириной `scale`, каждый следующий вдвое мельче и ниже;
/// потом степень `sharp`.
fn fbm(seed: u32, x: f32, z: f32, scale: f32, octaves: u32, sharp: f32) -> f32 {
    let (mut sum, mut amp, mut total, mut f) = (0.0, 1.0, 0.0, 1.0 / scale);
    for o in 0..octaves.clamp(1, 12) {
        let s = seed.wrapping_add(o.wrapping_mul(0x68e3_1da4));
        sum += value_noise_2d(s, x * f, z * f) * amp;
        total += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    (sum / total).clamp(0.0, 1.0).powf(sharp.max(0.05))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(text: &str) -> HeightDesc {
        ron::from_str(text).unwrap()
    }

    fn rules() -> Vec<LayerRule> {
        vec![
            // Песок у воды, трава на пологом, камень на крутом, снег высоко.
            LayerRule {
                below: 2.0,
                ..LayerRule::default()
            },
            LayerRule {
                above: 18.0,
                ..LayerRule::default()
            },
            LayerRule {
                slope: [0.0, 30.0],
                ..LayerRule::default()
            },
            LayerRule::default(),
        ]
    }

    #[test]
    fn noise_hills_fill_chunks_and_answer_height() {
        let d = desc("(chunks: (2, 2), shape: Noise(seed: 7, height: 24.0))");
        let map = HeightMap::new(&d, rules()).unwrap();
        assert_eq!(map.points(), [256, 256]);
        assert_eq!(map.size(), [128.0, 128.0]);
        assert_eq!(map.origin(), [-64.0, -64.0]);
        let [lo, hi] = map.range();
        assert!(lo >= 0.0 && hi <= 24.0 && hi - lo > 6.0, "{lo}..{hi}");
        // Высота в точке сетки — её значение, между точками — между ними.
        let (x, z) = (-64.0 + 10.0 * 0.5, -64.0 + 20.0 * 0.5);
        assert_eq!(map.height(x, z), map.point(10, 20));
        let mid = map.height(x + 0.25, z);
        let (a, b) = (map.point(10, 20), map.point(11, 20));
        assert!(mid >= a.min(b) - 1e-4 && mid <= a.max(b) + 1e-4);
        // Тот же шум по ту сторону края куска (без шва).
        let across = (map.point(127, 50) - map.point(128, 50)).abs();
        assert!(across < 0.5, "шов на краю куска: {across}");
        // Тот же файл — та же земля.
        let again = HeightMap::new(&d, rules()).unwrap();
        assert_eq!(again.point(77, 99), map.point(77, 99));
    }

    #[test]
    fn layers_follow_height_slope_and_brush() {
        let flat = desc("(chunks: (1, 1), shape: Flat(height: 5.0))");
        let mut map = HeightMap::new(&flat, rules()).unwrap();
        assert_eq!(map.slope(0.0, 0.0), 0.0);
        assert_eq!(map.layer(0.0, 0.0), 2, "ровное на 5 м — трава");
        // Крутой склон: точки по x поднимаются на 1 м за шаг (63°).
        for gj in 0..POINTS {
            for gi in 0..POINTS {
                map.set_point(gi, gj, 5.0 + gi as f32 * 1.0);
            }
        }
        let x = map.origin()[0] + 5.0;
        assert!(map.slope(x, 0.0) > 60.0);
        assert_eq!(map.layer(x, 0.0), 3, "крутое — камень");
        let low = desc("(chunks: (1, 1), shape: Flat(height: 1.0))");
        let mut low = HeightMap::new(&low, rules()).unwrap();
        assert_eq!(low.layer(0.0, 0.0), 0, "низко — песок");
        // Кисть: круг 3 м — правило 1, середина его берёт, а за кругом — по правилам.
        low.take_dirty();
        let changed = low.paint(0.0, 0.0, 3.0, Some(1));
        assert!(changed > 100, "{changed}");
        assert_eq!(low.layer(0.0, 0.0), 1);
        assert_eq!(low.layer(10.0, 0.0), 0);
        assert_eq!(low.take_dirty(), vec![0]);
        low.paint(0.0, 0.0, 3.0, None);
        assert_eq!(low.layer(0.0, 0.0), 0);
    }

    #[test]
    fn edits_mark_only_their_chunks() {
        let d = desc("(chunks: (3, 2), step: 1.0, shape: Flat(height: 0.0))");
        let mut map = HeightMap::new(&d, Vec::new()).unwrap();
        assert_eq!(map.take_dirty().len(), 6);
        assert!(map.take_dirty().is_empty());
        map.set_point(200, 10, 3.0); // середина куска (1, 0)
        assert_eq!(map.take_dirty(), vec![1]);
        map.set_point(128, 128, 3.0); // первая точка куска (1, 1): задеты и соседи
        assert_eq!(map.take_dirty(), vec![0, 1, 3, 4]);
    }

    #[test]
    fn coarse_mesh_fits_the_budget_and_matches_height() {
        let d = desc("(chunks: (4, 4), shape: Noise(seed: 3, height: 30.0))");
        let map = HeightMap::new(&d, rules()).unwrap();
        let stride = map.stride_for(40_000);
        assert_eq!(stride, 4);
        let parts = map.mesh(stride);
        let total: usize = parts.iter().map(|p| p.triangles.len()).sum();
        assert!(total <= 40_000 && total > 30_000, "{total}");
        assert!(parts.len() >= 2, "материалов {}", parts.len());
        for p in &parts {
            for (t, n) in p.triangles.iter().zip(&p.normals) {
                // Вершины лежат на земле, нормали смотрят вверх, грань — тоже.
                for (v, nv) in t.iter().zip(n) {
                    assert!((map.height(v[0], v[2]) - v[1]).abs() < 1e-3);
                    assert!(nv[1] > 0.0);
                }
                let e1 = [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]];
                let e2 = [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]];
                let up = e1[2] * e2[0] - e1[0] * e2[2];
                assert!(up > 0.0, "грань смотрит вниз");
            }
        }
    }

    #[test]
    fn bad_sizes_are_refused() {
        for t in [
            "(chunks: (0, 1), shape: Flat(height: 0.0))",
            "(chunks: (65, 1), shape: Flat(height: 0.0))",
            "(chunks: (1, 1), step: 0.0, shape: Flat(height: 0.0))",
        ] {
            assert!(HeightMap::new(&desc(t), Vec::new()).is_err(), "{t}");
        }
    }
}
