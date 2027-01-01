//! Пробы света (Кр.3): сетка точек над неподвижным, в каждой — свет, приходящий со всех
//! сторон (небо, закрытое предметами, и свет, отражённый от освещённых солнцем поверхностей).
//! Печёт видеокарта (`shaders/probe_bake.slang`) один раз, когда неподвижное или небо
//! поменялось; освещение берёт из ближайших проб свет на поверхность вместо одного неба
//! (`shaders/include/probes.slang`). Здесь — эталон на процессоре: раскладка сетки,
//! направления лучей пробы, сферические гармоники первого порядка и веса соседних проб.
//!
//! Гармоники — четыре на цвет (полосы 0 и 1): этого хватает для рассеянного света (его
//! подробности размывает косинус), а запись пробы — 16 чисел.

use glam::{IVec3, Vec3};

/// Лучей на пробу: столько потоков в группе печи.
pub const PROBE_RAYS: u32 = 64;
/// Чисел на пробу в буфере: 4 гармоники × RGB, доля «снаружи», запас.
pub const PROBE_FLOATS: usize = 16;
/// Слов записи сетки в буфере сцены (адрес — `shape3d::SCENE_PROBES`).
pub const PROBE_RECORD_WORDS: usize = 12;
/// Наибольшее число проб: больше — шаг сетки растёт.
pub const MAX_PROBES: u32 = 32 * 1024;
/// Шаг сетки не мельче, м.
pub const MIN_SPACING: f32 = 1.0;
/// Запас вокруг неподвижного, м.
const MARGIN: f32 = 1.5;

/// Сетка проб: угол (проба 0, 0, 0), шаг и число проб по осям.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProbeGrid {
    pub origin: Vec3,
    pub spacing: f32,
    pub dims: [u32; 3],
}

impl ProbeGrid {
    /// Сетка на коробку `lo`…`hi` с запасом: шаг не мельче [`MIN_SPACING`] и такой, чтобы
    /// проб было не больше [`MAX_PROBES`]. Снизу сетка начинается чуть ниже коробки: пробы
    /// у самого пола нужны, чтобы низ стен брал свет от мостовой.
    pub fn around(lo: Vec3, hi: Vec3) -> Option<ProbeGrid> {
        if !(lo.is_finite() && hi.is_finite()) || lo.cmpgt(hi).any() {
            return None;
        }
        let lo = lo - Vec3::splat(MARGIN);
        let hi = hi + Vec3::splat(MARGIN);
        let size = hi - lo;
        let mut spacing = MIN_SPACING;
        let count = |s: f32| {
            let d = (size / s).ceil() + Vec3::ONE;
            (d.x as u64) * (d.y as u64) * (d.z as u64)
        };
        while count(spacing) > u64::from(MAX_PROBES) {
            spacing *= 1.25;
        }
        let d = (size / spacing).ceil() + Vec3::ONE;
        Some(ProbeGrid {
            origin: lo,
            spacing,
            dims: [d.x as u32, d.y as u32, d.z as u32],
        })
    }

    pub fn count(&self) -> u32 {
        self.dims[0] * self.dims[1] * self.dims[2]
    }

    /// Номер пробы → её место по осям (x быстрее всех, потом z, потом y). Как `probe_cell`.
    pub fn cell(&self, index: u32) -> IVec3 {
        let [x, _, z] = self.dims;
        IVec3::new(
            (index % x) as i32,
            (index / (x * z)) as i32,
            ((index / x) % z) as i32,
        )
    }

    pub fn index(&self, c: IVec3) -> u32 {
        let [x, _, z] = self.dims;
        c.x as u32 + x * (c.z as u32 + z * c.y as u32)
    }

    pub fn position(&self, c: IVec3) -> Vec3 {
        self.origin + c.as_vec3() * self.spacing
    }

    /// Запись для буфера сцены: угол (3), шаг (1), число по осям (3), готова (1), адрес
    /// буфера проб (2: младшие и старшие 32 бита), запас.
    pub fn words(&self, buffer: u64, ready: bool) -> Vec<u32> {
        let mut w = vec![0u32; PROBE_RECORD_WORDS];
        w[0] = self.origin.x.to_bits();
        w[1] = self.origin.y.to_bits();
        w[2] = self.origin.z.to_bits();
        w[3] = self.spacing.to_bits();
        w[4..7].copy_from_slice(&self.dims);
        w[7] = u32::from(ready);
        w[8] = buffer as u32;
        w[9] = (buffer >> 32) as u32;
        w
    }
}

/// Направление луча `k` из [`PROBE_RAYS`]: равномерно по сфере (спираль Фибоначчи), одно
/// и то же у всех проб — печь без шума. Как `probe_ray`.
pub fn probe_ray(k: u32) -> Vec3 {
    let n = PROBE_RAYS as f32;
    let y = 1.0 - (k as f32 + 0.5) / n * 2.0;
    let r = (1.0 - y * y).max(0.0).sqrt();
    let phi = k as f32 * 2.399_963;
    Vec3::new(r * phi.cos(), y, r * phi.sin())
}

/// Гармоники полос 0 и 1 в направлении `d` (первые четыре из `sky::sh_basis`).
pub fn sh1_basis(d: Vec3) -> [f32; 4] {
    [0.282_095, 0.488_603 * d.y, 0.488_603 * d.z, 0.488_603 * d.x]
}

/// Гармоники света пробы по яркостям лучей [`probe_ray`] (`radiance[k]` — что видит луч k).
/// Как сумма в `probe_bake.slang`.
pub fn project(radiance: &[Vec3]) -> [Vec3; 4] {
    let mut c = [Vec3::ZERO; 4];
    let weight = 4.0 * std::f32::consts::PI / radiance.len() as f32;
    for (k, l) in radiance.iter().enumerate() {
        let b = sh1_basis(probe_ray(k as u32));
        for i in 0..4 {
            c[i] += *l * b[i] * weight;
        }
    }
    c
}

/// Свет на поверхность с нормалью `n` (освещённость / π, как `Sky::ambient`): гармоники,
/// свёрнутые с косинусом (полоса 0 — π, полоса 1 — 2π/3). Как `probe_irradiance`.
pub fn irradiance(c: &[Vec3; 4], n: Vec3) -> Vec3 {
    let b = sh1_basis(n);
    (c[0] * b[0] + (c[1] * b[1] + c[2] * b[2] + c[3] * b[3]) * (2.0 / 3.0)).max(Vec3::ZERO)
}

/// Доля пробы «снаружи» по числу лучей, попавших в изнанку формы (проба внутри стены или
/// под полом): 1 — снаружи, 0 — внутри. Как в `probe_bake.slang`.
pub fn outside(backfaces: u32) -> f32 {
    let share = backfaces as f32 / PROBE_RAYS as f32;
    (1.0 - (share - 0.1) * 4.0).clamp(0.0, 1.0)
}

/// Веса восьми проб вокруг точки `p` с нормалью `n`: по расстоянию (трилинейно) и по
/// стороне (проба за поверхностью почти не берётся — иначе свет протекает сквозь стены).
/// `None` — точка вне сетки. Как `probe_light`.
pub fn corner_weights(grid: &ProbeGrid, p: Vec3, n: Vec3) -> Option<[(IVec3, f32); 8]> {
    let q = (p + n * (0.3 * grid.spacing) - grid.origin) / grid.spacing;
    let top = Vec3::new(
        grid.dims[0] as f32 - 1.0,
        grid.dims[1] as f32 - 1.0,
        grid.dims[2] as f32 - 1.0,
    );
    if q.cmplt(Vec3::ZERO).any() || q.cmpgt(top).any() {
        return None;
    }
    let base = q.floor().min(top - Vec3::ONE).max(Vec3::ZERO);
    let f = q - base;
    let mut out = [(IVec3::ZERO, 0.0); 8];
    for (k, slot) in out.iter_mut().enumerate() {
        let o = IVec3::new((k & 1) as i32, ((k >> 1) & 1) as i32, ((k >> 2) & 1) as i32);
        let c = base.as_ivec3() + o;
        let t = Vec3::new(
            if o.x == 1 { f.x } else { 1.0 - f.x },
            if o.y == 1 { f.y } else { 1.0 - f.y },
            if o.z == 1 { f.z } else { 1.0 - f.z },
        );
        let to = grid.position(c) - p;
        let side = if to.length_squared() > 1e-8 {
            let s = to.normalize().dot(n) * 0.5 + 0.5;
            (s * s).max(0.02)
        } else {
            1.0
        };
        *slot = (c, t.x * t.y * t.z * side);
    }
    Some(out)
}

/// Доля света проб у края сетки: 1 — дальше одного шага от края, 0 — на краю (за краем —
/// свет неба, и шва нет). Как `share` в `probe_light`.
pub fn edge_share(grid: &ProbeGrid, p: Vec3, n: Vec3) -> f32 {
    let q = (p + n * (0.3 * grid.spacing) - grid.origin) / grid.spacing;
    let top = Vec3::new(
        grid.dims[0] as f32 - 1.0,
        grid.dims[1] as f32 - 1.0,
        grid.dims[2] as f32 - 1.0,
    );
    q.min(top - q).min_element().clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ровный_свет_даёт_ту_же_яркость() {
        let c = project(&vec![Vec3::splat(0.7); PROBE_RAYS as usize]);
        for n in [Vec3::Y, -Vec3::X, Vec3::new(0.3, -0.5, 0.8).normalize()] {
            let e = irradiance(&c, n);
            assert!(
                (e - Vec3::splat(0.7)).abs().max_element() < 0.02,
                "{n}: {e}"
            );
        }
    }

    #[test]
    fn свет_сверху_светит_на_пол_а_не_на_потолок() {
        // Яркое полушарие сверху: на поверхность, смотрящую вверх, — около 1 (всё
        // полушарие), вбок — половина, вниз — почти ничего.
        let radiance: Vec<Vec3> = (0..PROBE_RAYS)
            .map(|k| Vec3::splat(if probe_ray(k).y > 0.0 { 1.0 } else { 0.0 }))
            .collect();
        let c = project(&radiance);
        let up = irradiance(&c, Vec3::Y).x;
        let side = irradiance(&c, Vec3::X).x;
        let down = irradiance(&c, -Vec3::Y).x;
        assert!((up - 1.0).abs() < 0.15, "{up}");
        assert!((side - 0.5).abs() < 0.05, "{side}");
        assert!(down < 0.15, "{down}");
    }

    #[test]
    fn лучи_равномерны() {
        let sum: Vec3 = (0..PROBE_RAYS).map(probe_ray).sum();
        assert!(sum.length() < 0.5, "{sum}");
        for k in 0..PROBE_RAYS {
            assert!((probe_ray(k).length() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn сетка_покрывает_коробку_и_не_разрастается() {
        let g = ProbeGrid::around(Vec3::new(-10.0, 0.0, -8.0), Vec3::new(10.0, 6.0, 8.0))
            .expect("сетка");
        assert_eq!(g.spacing, MIN_SPACING);
        let far = g.position(IVec3::new(
            g.dims[0] as i32 - 1,
            g.dims[1] as i32 - 1,
            g.dims[2] as i32 - 1,
        ));
        assert!(far.cmpge(Vec3::new(10.0, 6.0, 8.0)).all(), "{far}");
        assert!(g.origin.cmple(Vec3::new(-10.0, 0.0, -8.0)).all());
        let big = ProbeGrid::around(Vec3::splat(-300.0), Vec3::splat(300.0)).expect("сетка");
        assert!(big.count() <= MAX_PROBES && big.spacing > 10.0, "{big:?}");
        for i in [0, 7, g.count() - 1] {
            assert_eq!(g.index(g.cell(i)), i);
        }
    }

    #[test]
    fn веса_в_сумме_один_и_не_берут_из_за_стены() {
        let g = ProbeGrid::around(Vec3::ZERO, Vec3::splat(4.0)).expect("сетка");
        let p = Vec3::new(2.3, 1.2, 2.7);
        let w = corner_weights(&g, p, Vec3::Y).expect("внутри");
        // Пробы над точкой весят больше, чем такие же под ней.
        let above: f32 = w
            .iter()
            .filter(|(c, _)| g.position(*c).y > p.y)
            .map(|x| x.1)
            .sum();
        let below: f32 = w
            .iter()
            .filter(|(c, _)| g.position(*c).y <= p.y)
            .map(|x| x.1)
            .sum();
        assert!(above > below * 3.0, "{above} {below}");
        assert!(corner_weights(&g, Vec3::splat(-50.0), Vec3::Y).is_none());
        // У края сетки свет проб плавно уступает небу.
        assert_eq!(edge_share(&g, p, Vec3::Y), 1.0);
        let edge = g.origin + Vec3::new(0.1, 3.0, 3.0) - Vec3::Y * 0.3;
        assert!(edge_share(&g, edge, Vec3::Y) < 0.2);
    }

    #[test]
    fn изнанка_гасит_пробу() {
        assert_eq!(outside(0), 1.0);
        assert_eq!(outside(PROBE_RAYS / 2), 0.0);
    }
}
