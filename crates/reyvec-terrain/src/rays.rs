//! Земля для лучей видеокарты (10.14): карта высот одним списком слов — высоты точек,
//! пирамида максимумов и правила материала — и тот же луч, что в шейдере
//! (`include/terrain.slang`), на процессоре: по нему проверяется шейдер, и им же можно
//! спросить «куда попал луч» (мышь, прицел).
//!
//! Луч по карте высот с пирамидой максимумов (Tevs, Ihrke, Seidel, «Maximum Mipmaps for
//! Fast, Accurate, and Scalable Dynamic Height Field Rendering», 2008). Уровень `k`
//! пирамиды — квадраты по 2^k ячеек сетки, в каждом наибольшая высота его точек. Луч
//! идёт по квадратам: если на всём отрезке внутри квадрата он выше его максимума, квадрат
//! пропускается целиком, и следующий берётся уровнем выше; иначе — спуск уровнем ниже. В
//! ячейке (уровень 0) земля — два треугольника (диагональ (i, j)–(i+1, j+1), как в
//! [`HeightMap::height`]), высота луча над ними меняется линейно на двух отрезках, и
//! точка встречи находится точно.

use crate::height::{HeightMap, POINTS};
use crate::sea::{BLUR_PER_METER, Sea};

/// Слов в заголовке раздела земли.
pub const HEADER: usize = 32;
/// Больше правил материала шейдер не читает.
pub const MAX_RULES: usize = 8;
/// Слов на правило: выше, ниже, наименьший и наибольший y нормали, номер материала, 3
/// запасных.
pub const RULE_WORDS: usize = 8;
/// Больше уровней пирамиды не бывает (карта до 2^15 ячеек по стороне).
pub const MAX_LEVELS: usize = 15;
/// Больше шагов луча шейдер не делает (луч, не встретивший землю, — небо).
pub const MAX_STEPS: u32 = 384;

// Раскладка заголовка (как TERRAIN_* в include/terrain.slang).
const W: usize = 0;
const H: usize = 1;
const OX: usize = 2;
const OZ: usize = 3;
const STEP: usize = 4;
const LEVELS: usize = 5;
const RULES: usize = 6;
const MASK: usize = 7;
const HEIGHTS: usize = 8;
const LEVEL_AT: usize = 9; // 15 слов: где уровни 1..15
const YMIN: usize = 24;
const YMAX: usize = 25;
const CUTS: usize = 26; // вырезов (10.18)
const CUT_AT: usize = 27; // где они
const SEA: usize = 28; // где раздел воды (10.19), 0 — воды нет
/// Слово заголовка: где карта текущей воды (10.20) — раздел того же вида, приписанный
/// следом при сборке кадра (0 — нет).
pub const FLOW_WORD: usize = reyvec_frame::TERRAIN_FLOW_WORD;
/// Слово заголовка: где нетронутые высоты (Мт.5, 0 — нет) — копия высот, какой земля
/// была при сборке раздела. Правки (воронки, лопата) меняют только высоты, поэтому
/// «глубина под нетронутой поверхностью» показывает в раскопе слои почвы.
const UNTOUCHED: usize = 30;
/// Сколько раз луч может пройти вырез насквозь и искать землю дальше.
pub const CUT_ROUNDS: u32 = 8;
/// Шагов по пустоте одного выреза (шаг — расстояние до стенки).
pub const CUT_STEPS: u32 = 64;
/// Ближе этого к стенке выреза — на стенке, м.
pub const CUT_EPS: f32 = 1e-3;

/// Земля для лучей: слова раздела (как их читает шейдер) и сколько точек карты
/// пропущено (`stride` — каждая какая точка взята, 1 — все).
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainRays {
    pub words: Vec<u32>,
    pub stride: usize,
}

/// Попадание луча: расстояние вдоль луча, нормаль и номер материала сцены.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainHit {
    pub t: f32,
    pub normal: [f32; 3],
    pub material: u32,
}

impl TerrainRays {
    /// Раздел земли не больше `budget` слов: если все точки не влезают, берётся каждая
    /// вторая (четвёртая…), шаг растёт. `materials` — номер материала сцены для каждого
    /// правила карты.
    pub fn new(map: &HeightMap, materials: &[u32], budget: usize) -> Self {
        Self::sized(map, materials, budget, None)
    }

    /// То же, с копией нетронутых высот (Мт.5, слово 30): для материалов-почв, у которых
    /// в раскопе видны слои. `untouched` — карта того же размера, какой земля была до
    /// лепки (обычно до `sculpt` файла); копия входит в `budget`.
    pub fn with_untouched(
        map: &HeightMap,
        untouched: &HeightMap,
        materials: &[u32],
        budget: usize,
    ) -> Self {
        Self::sized(map, materials, budget, Some(untouched))
    }

    fn sized(
        map: &HeightMap,
        materials: &[u32],
        budget: usize,
        untouched: Option<&HeightMap>,
    ) -> Self {
        let [pw, ph] = map.points();
        let mut stride = 1;
        // Высоты, пирамида (около трети), маска (четверть слова на точку) и копия высот.
        let copy = if untouched.is_some() { 5 } else { 0 };
        while {
            let (w, h) = (pw.div_ceil(stride), ph.div_ceil(stride));
            HEADER + MAX_RULES * RULE_WORDS + w * h * (8 + copy) / 5 + w * h / 4 > budget
        } && stride < 64
        {
            stride *= 2;
        }
        let untouched = untouched.map(|u| {
            let (w, h) = (pw.div_ceil(stride), ph.div_ceil(stride));
            (0..h)
                .flat_map(|j| {
                    (0..w).map(move |i| {
                        u.point((i * stride) as isize, (j * stride) as isize)
                            .to_bits()
                    })
                })
                .collect()
        });
        Self::build(map, materials, stride, untouched)
    }

    /// `untouched`: слова копии нетронутых высот (той же сетки) или `None` — без копии.
    fn build(
        map: &HeightMap,
        materials: &[u32],
        stride: usize,
        untouched: Option<Vec<u32>>,
    ) -> Self {
        let [pw, ph] = map.points();
        let (w, h) = (pw.div_ceil(stride), ph.div_ceil(stride));
        let step = map.step() * stride as f32;
        let at = |i: usize, j: usize| map.point((i * stride) as isize, (j * stride) as isize);
        let mut words = vec![0u32; HEADER];
        words[W] = w as u32;
        words[H] = h as u32;
        words[OX] = map.origin()[0].to_bits();
        words[OZ] = map.origin()[1].to_bits();
        words[STEP] = step.to_bits();
        let rules = map.rules();
        let count = rules.len().min(MAX_RULES);
        words[RULES] = count as u32;
        for (k, r) in rules.iter().take(count).enumerate() {
            // Наклон в градусах → y нормали: круче — меньше.
            let lo_y = r.slope[1].clamp(0.0, 90.0).to_radians().cos();
            let hi_y = r.slope[0].clamp(0.0, 90.0).to_radians().cos();
            let material = materials.get(k).copied().unwrap_or(0);
            words.extend([
                r.above.max(-1e30).to_bits(),
                r.below.min(1e30).to_bits(),
                (lo_y - 1e-4).to_bits(),
                (hi_y + 1e-4).to_bits(),
                material,
                0,
                0,
                0,
            ]);
        }
        words.resize(HEADER + MAX_RULES * RULE_WORDS, 0);
        // Высоты точек.
        words[HEIGHTS] = words.len() as u32;
        let [mut lo, mut hi] = [f32::INFINITY, f32::NEG_INFINITY];
        for j in 0..h {
            for i in 0..w {
                let y = at(i, j);
                lo = lo.min(y);
                hi = hi.max(y);
                words.push(y.to_bits());
            }
        }
        words[YMIN] = lo.to_bits();
        words[YMAX] = hi.to_bits();
        // Пирамида: уровень 1 — по точкам квадрата 2 × 2 ячейки (3 × 3 точки), дальше —
        // по четырём квадратам ниже.
        let (mut cw, mut ch) = (w - 1, h - 1);
        let mut below: Vec<f32> = Vec::new();
        let mut level = 0;
        while (cw > 1 || ch > 1) && level < MAX_LEVELS {
            level += 1;
            let (nw, nh) = (cw.div_ceil(2), ch.div_ceil(2));
            let mut here = Vec::with_capacity(nw * nh);
            for b in 0..nh {
                for a in 0..nw {
                    let mut m = f32::NEG_INFINITY;
                    if level == 1 {
                        for j in 2 * b..=(2 * b + 2).min(h - 1) {
                            for i in 2 * a..=(2 * a + 2).min(w - 1) {
                                m = m.max(at(i, j));
                            }
                        }
                    } else {
                        for j in 2 * b..(2 * b + 2).min(ch) {
                            for i in 2 * a..(2 * a + 2).min(cw) {
                                m = m.max(below[j * cw + i]);
                            }
                        }
                    }
                    here.push(m);
                }
            }
            words[LEVEL_AT + level - 1] = words.len() as u32;
            words.extend(here.iter().map(|y| y.to_bits()));
            below = here;
            (cw, ch) = (nw, nh);
        }
        words[LEVELS] = level as u32;
        // Маска кисти: по байту на точку, четыре в слове; нет пятен — нет и маски.
        let painted = (0..h).any(|j| (0..w).any(|i| map.mask(i * stride, j * stride) != 0));
        if painted {
            words[MASK] = words.len() as u32;
            let mut packed = vec![0u32; (w * h).div_ceil(4)];
            for j in 0..h {
                for i in 0..w {
                    let k = j * w + i;
                    packed[k / 4] |= u32::from(map.mask(i * stride, j * stride)) << (8 * (k % 4));
                }
            }
            words.extend(packed);
        }
        if let Some(copy) = untouched {
            debug_assert_eq!(copy.len(), w * h);
            words[UNTOUCHED] = words.len() as u32;
            words.extend(copy);
        }
        let mut out = Self { words, stride };
        out.write_cuts(map);
        out
    }

    /// Вырезы в конец раздела (там всегда последние): старые снимаются, новые пишутся.
    /// Коробка земли опускается до низа вырезов: пустота ниже карты тоже в ней.
    /// Хвост раздела: вода (10.19, как была), потом вырезы карты. Низ коробки земли
    /// опускается до самого глубокого выреза.
    fn write_cuts(&mut self, map: &HeightMap) {
        let sea = self.sea_words().map(<[u32]>::to_vec);
        let mut cuts = Vec::new();
        let mut low = self.f(YMIN);
        for c in map.cuts() {
            cuts.extend(c.words());
            low = low.min(c.bounds().0[1]);
        }
        self.write_tail(sea, map.cuts().len(), cuts);
        self.words[YMIN] = low.to_bits();
    }

    /// Переписывает хвост раздела: слова воды и `count` вырезов.
    fn write_tail(&mut self, sea: Option<Vec<u32>>, count: usize, cuts: Vec<u32>) {
        let tail = [self.words[SEA], self.words[CUT_AT]]
            .into_iter()
            .filter(|&a| a != 0)
            .min();
        if let Some(at) = tail {
            self.words.truncate(at as usize);
        }
        self.words[SEA] = match sea {
            Some(words) => {
                let at = self.words.len() as u32;
                self.words.extend(words);
                at
            }
            None => 0,
        };
        self.words[CUTS] = count as u32;
        self.words[CUT_AT] = if count == 0 {
            0
        } else {
            self.words.len() as u32
        };
        self.words.extend(cuts);
    }

    /// Раздел заново по карте, с той же водой.
    fn rebuilt(&self, map: &HeightMap, stride: usize) -> Self {
        let sea = self.sea_words().map(<[u32]>::to_vec);
        let untouched = (self.words[UNTOUCHED] != 0).then(|| {
            let (w, h) = self.size();
            let at = self.words[UNTOUCHED] as usize;
            self.words[at..at + (w * h) as usize].to_vec()
        });
        let mut out = Self::build(map, &self.materials(), stride, untouched);
        if sea.is_some() {
            let cuts = out.cut_words().to_vec();
            out.write_tail(sea, out.words[CUTS] as usize, cuts);
        }
        out
    }

    fn sea_words(&self) -> Option<&[u32]> {
        let at = self.words[SEA] as usize;
        (at != 0).then(|| &self.words[at..at + crate::sea::SEA_WORDS])
    }

    fn cut_words(&self) -> &[u32] {
        let at = self.words[CUT_AT] as usize;
        if at == 0 {
            return &[];
        }
        &self.words[at..at + self.words[CUTS] as usize * crate::cut::CUT_WORDS]
    }

    /// Вода с волнами (10.19) материалом `material`; `None` — убрать воду.
    pub fn set_sea(&mut self, sea: Option<&Sea>, material: u32) {
        let cuts = self.cut_words().to_vec();
        let count = self.words[CUTS] as usize;
        self.write_tail(sea.map(|s| s.words(material)), count, cuts);
    }

    /// Вода раздела, если есть.
    pub fn sea(&self) -> Option<Sea> {
        self.sea_words().map(Sea::from_words)
    }

    /// Попадание луча в землю, текущую воду `flow` (10.20, карта высот верха воды) или
    /// воду с волнами — что раньше, в том же порядке, что в шейдере.
    pub fn hit_with_water(
        &self,
        flow: Option<&TerrainRays>,
        from: [f32; 3],
        dir: [f32; 3],
        limit: f32,
        time: f32,
    ) -> Option<TerrainHit> {
        let mut best = self.hit(from, dir, limit);
        if let Some(f) = flow
            && let Some(t) = f.field_ray(from, dir, best.map_or(limit, |g| g.t)).0
        {
            let p = [0, 1, 2].map(|k| from[k] + dir[k] * t);
            let normal = f.normal(p[0], p[2]);
            best = Some(TerrainHit {
                t,
                normal,
                material: f.material_at(p, normal),
            });
        }
        let near = best.map_or(limit, |h| h.t);
        if let Some(words) = self.sea_words() {
            let sea = Sea::from_words(words);
            if let Some(t) = sea.ray(from, dir, near, time) {
                let p = [0, 1, 2].map(|k| from[k] + dir[k] * t);
                return Some(TerrainHit {
                    t,
                    normal: sea.normal(p[0], p[2], time, BLUR_PER_METER * t),
                    material: words[1],
                });
            }
        }
        best
    }

    /// Попадание луча в землю или в воду с волнами (что раньше) в момент `time`: на
    /// берегу вода ниже земли — луч видит землю, над дном — воду.
    pub fn hit_with_sea(
        &self,
        from: [f32; 3],
        dir: [f32; 3],
        limit: f32,
        time: f32,
    ) -> Option<TerrainHit> {
        self.hit_with_water(None, from, dir, limit, time)
    }

    /// Переписывает раздел там, где карта изменилась (10.17): высоты и маску точек кусков
    /// `chunks` (номера как у [`HeightMap::take_dirty`]) и задетые квадраты пирамиды.
    /// Наименьшая и наибольшая высота только раздвигаются (земле лучей они — коробка, в
    /// которой её искать). Если маски не было, а правка её нарисовала, раздел собирается
    /// заново.
    pub fn update(&mut self, map: &HeightMap, chunks: &[usize]) {
        let (w, h) = self.size();
        let (w, h) = (w as usize, h as usize);
        let [pw, ph] = map.points();
        if pw.div_ceil(self.stride) != w || ph.div_ceil(self.stride) != h {
            // Другая карта: только заново.
            *self = self.rebuilt(map, self.stride);
            return;
        }
        let s = self.stride;
        let per_row = map.chunks()[0];
        let heights = self.words[HEIGHTS] as usize;
        let mask = self.words[MASK] as usize;
        let [mut lo, mut hi] = [self.f(YMIN), self.f(YMAX)];
        for &c in chunks {
            let (cx, cz) = (c % per_row, c / per_row);
            // Точки куска в сетке лучей: каждая `stride`-я точка карты.
            let (gi0, gj0) = (cx * POINTS, cz * POINTS);
            let (i0, j0) = (gi0.div_ceil(s), gj0.div_ceil(s));
            let i1 = ((gi0 + POINTS - 1) / s).min(w - 1);
            let j1 = ((gj0 + POINTS - 1) / s).min(h - 1);
            if i0 > i1 || j0 > j1 {
                continue;
            }
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let y = map.point((i * s) as isize, (j * s) as isize);
                    lo = lo.min(y);
                    hi = hi.max(y);
                    let k = j * w + i;
                    self.words[heights + k] = y.to_bits();
                    let m = map.mask(i * s, j * s);
                    if mask == 0 {
                        if m != 0 {
                            *self = self.rebuilt(map, s);
                            return;
                        }
                    } else {
                        let word = &mut self.words[mask + k / 4];
                        *word =
                            (*word & !(0xff << (8 * (k % 4)))) | (u32::from(m) << (8 * (k % 4)));
                    }
                }
            }
            // Квадраты пирамиды над точками i0..=i1, j0..=j1: квадрат `a` уровня 1 берёт
            // точки 2a..=2a+2, уровня выше — квадраты 2a и 2a+1 ниже.
            let (mut cw, mut ch) = (w - 1, h - 1);
            let (mut a0, mut a1) = (i0.saturating_sub(2) / 2, i1 / 2);
            let (mut b0, mut b1) = (j0.saturating_sub(2) / 2, j1 / 2);
            for level in 1..=self.words[LEVELS] as usize {
                let (nw, nh) = (cw.div_ceil(2), ch.div_ceil(2));
                if level > 1 {
                    (a0, a1, b0, b1) = (a0 / 2, a1 / 2, b0 / 2, b1 / 2);
                }
                let here = self.words[LEVEL_AT + level - 1] as usize;
                let below = if level > 1 {
                    self.words[LEVEL_AT + level - 2] as usize
                } else {
                    0
                };
                for b in b0..=b1.min(nh - 1) {
                    for a in a0..=a1.min(nw - 1) {
                        let mut m = f32::NEG_INFINITY;
                        if level == 1 {
                            for j in 2 * b..=(2 * b + 2).min(h - 1) {
                                for i in 2 * a..=(2 * a + 2).min(w - 1) {
                                    m = m.max(self.f(heights + j * w + i));
                                }
                            }
                        } else {
                            for j in 2 * b..(2 * b + 2).min(ch) {
                                for i in 2 * a..(2 * a + 2).min(cw) {
                                    m = m.max(self.f(below + j * cw + i));
                                }
                            }
                        }
                        self.words[here + b * nw + a] = m.to_bits();
                    }
                }
                (cw, ch) = (nw, nh);
            }
        }
        self.words[YMIN] = lo.to_bits();
        self.words[YMAX] = hi.to_bits();
        self.write_cuts(map);
    }

    /// Номера материалов сцены по правилам (как их дали [`Self::new`]).
    fn materials(&self) -> Vec<u32> {
        (0..self.words[RULES] as usize)
            .map(|k| self.words[HEADER + k * RULE_WORDS + 4])
            .collect()
    }

    fn f(&self, k: usize) -> f32 {
        f32::from_bits(self.words[k])
    }

    fn size(&self) -> (i32, i32) {
        (self.words[W] as i32, self.words[H] as i32)
    }

    /// Высота точки сетки (за краем — ближняя точка края).
    fn point(&self, i: i32, j: i32) -> f32 {
        let (w, h) = self.size();
        let (i, j) = (i.clamp(0, w - 1), j.clamp(0, h - 1));
        self.f(self.words[HEIGHTS] as usize + (j * w + i) as usize)
    }

    /// Нетронутая высота над (x, z) (Мт.5): по копии высот, без неё — нынешняя. Как
    /// `terrain_untouched_height` в шейдере.
    pub fn untouched_height(&self, x: f32, z: f32) -> f32 {
        let at = self.words[UNTOUCHED] as usize;
        if at == 0 {
            return self.height(x, z);
        }
        let (w, h) = self.size();
        let point = |i: i32, j: i32| {
            let (i, j) = (i.clamp(0, w - 1), j.clamp(0, h - 1));
            self.f(at + (j * w + i) as usize)
        };
        let s = self.f(STEP);
        let fx = (x - self.f(OX)) / s;
        let fz = (z - self.f(OZ)) / s;
        let (i, j) = (fx.floor(), fz.floor());
        let (tx, tz) = (fx - i, fz - j);
        let (i, j) = (i as i32, j as i32);
        let (a, b, c, d) = (
            point(i, j),
            point(i + 1, j),
            point(i, j + 1),
            point(i + 1, j + 1),
        );
        if tx >= tz {
            a + (b - a) * tx + (d - b) * tz
        } else {
            a + (c - a) * tz + (d - c) * tx
        }
    }

    /// Высота над (x, z) по треугольникам ячейки — как [`HeightMap::height`].
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let s = self.f(STEP);
        let fx = (x - self.f(OX)) / s;
        let fz = (z - self.f(OZ)) / s;
        let (i, j) = (fx.floor(), fz.floor());
        let (tx, tz) = (fx - i, fz - j);
        let (i, j) = (i as i32, j as i32);
        let a = self.point(i, j);
        let b = self.point(i + 1, j);
        let c = self.point(i, j + 1);
        let d = self.point(i + 1, j + 1);
        if tx >= tz {
            a + (b - a) * tx + (d - b) * tz
        } else {
            a + (c - a) * tz + (d - c) * tx
        }
    }

    /// Нормаль над (x, z): по высотам через шаг в обе стороны.
    pub fn normal(&self, x: f32, z: f32) -> [f32; 3] {
        let s = self.f(STEP);
        let dx = self.height(x + s, z) - self.height(x - s, z);
        let dz = self.height(x, z + s) - self.height(x, z - s);
        let n = [-dx, 2.0 * s, -dz];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        n.map(|c| c / l)
    }

    /// Номер материала сцены над (x, z) с нормалью `n`.
    pub fn material(&self, x: f32, z: f32, n: [f32; 3]) -> u32 {
        self.material_at([x, self.height(x, z), z], n)
    }

    /// Номер материала сцены в точке `p` с нормалью `n`: правила берут высоту точки (в
    /// пещере — высоту стенки, а не верха горы).
    pub fn material_at(&self, p: [f32; 3], n: [f32; 3]) -> u32 {
        let (x, z) = (p[0], p[2]);
        let count = self.words[RULES] as usize;
        if count == 0 {
            return 0;
        }
        let rule = |k: usize| HEADER + k * RULE_WORDS;
        let mask = self.words[MASK] as usize;
        if mask != 0 {
            let s = self.f(STEP);
            let (w, h) = self.size();
            let i = ((x - self.f(OX)) / s).round() as i32;
            let j = ((z - self.f(OZ)) / s).round() as i32;
            if i >= 0 && j >= 0 && i < w && j < h {
                let k = (j * w + i) as usize;
                let m = (self.words[mask + k / 4] >> (8 * (k % 4))) & 0xff;
                if m > 0 && (m as usize) <= count {
                    return self.words[rule(m as usize - 1) + 4];
                }
            }
        }
        let y = p[1];
        for k in 0..count {
            let r = rule(k);
            if y >= self.f(r) && y < self.f(r + 1) && n[1] >= self.f(r + 2) && n[1] <= self.f(r + 3)
            {
                return self.words[r + 4];
            }
        }
        self.words[rule(count - 1) + 4]
    }

    /// Наибольшая высота квадрата (a, b) уровня `level` (0 — ячейка, по её углам).
    fn level_max(&self, level: u32, a: i32, b: i32) -> f32 {
        if level == 0 {
            let p = |di, dj| self.point(a + di, b + dj);
            return p(0, 0).max(p(1, 0)).max(p(0, 1)).max(p(1, 1));
        }
        let (w, h) = self.size();
        let cw = ((w - 1) + (1 << level) - 1) >> level;
        let _ = h;
        self.f(self.words[LEVEL_AT + level as usize - 1] as usize + (b * cw + a) as usize)
    }

    /// Расстояние до ближней стенки вырезов (внутри — меньше нуля, вырезов нет —
    /// бесконечность).
    pub fn cut_distance(&self, p: [f32; 3]) -> f32 {
        let at = self.words[CUT_AT] as usize;
        let mut d = f32::INFINITY;
        for k in 0..self.words[CUTS] as usize {
            let w = &self.words[at + k * crate::cut::CUT_WORDS..];
            let f = |i: usize| f32::from_bits(w[i]);
            let (a, b, r) = ([f(1), f(2), f(3)], [f(4), f(5), f(6)], f(7));
            let cut = match w[0] {
                0 => crate::Cut::Ball { at: a, radius: r },
                1 => crate::Cut::Tube {
                    from: a,
                    to: b,
                    radius: r,
                },
                _ => crate::Cut::Box {
                    at: a,
                    half: b,
                    round: r,
                },
            };
            d = d.min(cut.distance(p));
        }
        d
    }

    /// Первая встреча луча с землёй не дальше `limit`: расстояние вдоль луча (`dir` —
    /// единичный) и сколько шагов ушло. Луч, начавшийся под землёй, встречает её сразу.
    /// С вырезами (10.18): точка карты высот в вырезе — луч идёт по пустоте до стенки;
    /// стенка под картой высот — попадание, над ней — луч на воздухе ищет землю дальше.
    pub fn ray(&self, from: [f32; 3], dir: [f32; 3], limit: f32) -> (Option<f32>, u32) {
        if self.words[CUTS] == 0 {
            return self.field_ray(from, dir, limit);
        }
        let at = |t: f32| [0, 1, 2].map(|k| from[k] + dir[k] * t);
        let (mut t, mut steps) = (0.0f32, 0);
        for _ in 0..CUT_ROUNDS {
            let (hit, n) = self.field_ray(at(t), dir, limit - t);
            steps += n;
            let Some(h) = hit else {
                return (None, steps);
            };
            t += h;
            let mut d = self.cut_distance(at(t));
            if d >= 0.0 {
                return (Some(t), steps);
            }
            // В пустоте выреза: до стенки.
            let mut k = 0;
            while d < -CUT_EPS && k < CUT_STEPS {
                t += -d;
                if t > limit {
                    return (None, steps);
                }
                d = self.cut_distance(at(t));
                k += 1;
                steps += 1;
            }
            let p = at(t);
            if p[1] <= self.height(p[0], p[2]) {
                return (Some(t), steps);
            }
            t += 2.0 * CUT_EPS;
        }
        (None, steps)
    }

    /// Луч только по карте высот (без вырезов).
    fn field_ray(&self, from: [f32; 3], dir: [f32; 3], limit: f32) -> (Option<f32>, u32) {
        let s = self.f(STEP);
        let (w, h) = self.size();
        let lo = [self.f(OX), self.f(YMIN) - 0.01, self.f(OZ)];
        let hi = [
            lo[0] + (w - 1) as f32 * s,
            self.f(YMAX) + 0.01,
            lo[2] + (h - 1) as f32 * s,
        ];
        // Луч в коробке земли: от t0 до t1.
        let inv = dir.map(|d| {
            if d.abs() < 1e-12 {
                1e12_f32.copysign(d)
            } else {
                1.0 / d
            }
        });
        let (mut t0, mut t1) = (0.0f32, limit);
        for k in 0..3 {
            let a = (lo[k] - from[k]) * inv[k];
            let b = (hi[k] - from[k]) * inv[k];
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
        if t0 > t1 {
            return (None, 0);
        }
        let top = self.words[LEVELS];
        let cells = (w - 1, h - 1);
        let mut level = top;
        let mut t = t0;
        let y_at = |t: f32| from[1] + dir[1] * t;
        let mut steps = 0;
        while steps < MAX_STEPS {
            steps += 1;
            let size = (1i32 << level) as f32;
            let px = from[0] + dir[0] * t;
            let pz = from[2] + dir[2] * t;
            let cw = (cells.0 + (1 << level) - 1) >> level;
            let ch = (cells.1 + (1 << level) - 1) >> level;
            let a = (((px - lo[0]) / s / size).floor() as i32).clamp(0, cw - 1);
            let b = (((pz - lo[2]) / s / size).floor() as i32).clamp(0, ch - 1);
            // Где луч выходит из квадрата.
            let x0 = lo[0] + a as f32 * size * s;
            let z0 = lo[2] + b as f32 * size * s;
            let ex = if dir[0] > 0.0 {
                (x0 + size * s - from[0]) * inv[0]
            } else if dir[0] < 0.0 {
                (x0 - from[0]) * inv[0]
            } else {
                f32::INFINITY
            };
            let ez = if dir[2] > 0.0 {
                (z0 + size * s - from[2]) * inv[2]
            } else if dir[2] < 0.0 {
                (z0 - from[2]) * inv[2]
            } else {
                f32::INFINITY
            };
            let exit = ex.min(ez).min(t1).max(t);
            let top_here = self.level_max(level, a, b);
            if y_at(t).min(y_at(exit)) > top_here {
                // Квадрат целиком под лучом: дальше, уровнем выше.
                if exit >= t1 {
                    return (None, steps);
                }
                t = exit + 1e-4 * t.max(1.0);
                level = (level + 1).min(top);
                continue;
            }
            if level > 0 {
                level -= 1;
                continue;
            }
            // Ячейка: высота луча над землёй линейна на отрезках до и после диагонали.
            let gap = |t: f32| y_at(t) - self.height(from[0] + dir[0] * t, from[2] + dir[2] * t);
            let u = |t: f32| (from[0] + dir[0] * t - x0) - (from[2] + dir[2] * t - z0);
            let (ua, ub) = (u(t), u(exit));
            let mut cuts = [t, exit, exit];
            if (ua > 0.0) != (ub > 0.0) && (ua - ub).abs() > 1e-12 {
                cuts[1] = t + (exit - t) * ua / (ua - ub);
            }
            let mut fa = gap(cuts[0]);
            if fa <= 0.0 {
                return (Some(cuts[0]), steps);
            }
            for k in 1..3 {
                let fb = gap(cuts[k]);
                if fb <= 0.0 {
                    let (ta, tb) = (cuts[k - 1], cuts[k]);
                    return (Some(ta + (tb - ta) * fa / (fa - fb)), steps);
                }
                fa = fb;
            }
            if exit >= t1 {
                return (None, steps);
            }
            t = exit + 1e-4 * t.max(1.0);
            level = 1.min(top);
        }
        (None, steps)
    }

    /// Попадание луча с нормалью и материалом.
    pub fn hit(&self, from: [f32; 3], dir: [f32; 3], limit: f32) -> Option<TerrainHit> {
        let t = self.ray(from, dir, limit).0?;
        let p = [0, 1, 2].map(|k| from[k] + dir[k] * t);
        let normal = self.normal_at(p);
        Some(TerrainHit {
            t,
            normal,
            material: self.material_at(p, normal),
        })
    }

    /// Нормаль земли в точке `p` на ней: у стенки выреза — от стенки в пустоту, иначе
    /// по карте высот.
    pub fn normal_at(&self, p: [f32; 3]) -> [f32; 3] {
        if self.words[CUTS] != 0
            && self.cut_distance(p).abs() < 0.01
            && p[1] < self.height(p[0], p[2]) - 0.01
        {
            let e = 0.01;
            let g = [0, 1, 2].map(|k| {
                let mut a = p;
                let mut b = p;
                a[k] += e;
                b[k] -= e;
                self.cut_distance(b) - self.cut_distance(a)
            });
            let l = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
            if l > 0.0 {
                return g.map(|c| c / l);
            }
        }
        self.normal(p[0], p[2])
    }

    /// Доля света по направлению `dir` от точки `from` (1 — земля не заслоняет, 0 —
    /// заслоняет): луч до встречи с землёй, полутень — по самому низкому месту луча над
    /// землёй (`k` — жёсткость края, как у теней форм).
    pub fn light(&self, from: [f32; 3], dir: [f32; 3], far: f32, k: f32) -> f32 {
        if self.ray(from, dir, far).0.is_some() {
            return 0.0;
        }
        let s = self.f(STEP);
        let (w, h) = self.size();
        let (x1, z1) = (
            self.f(OX) + (w - 1) as f32 * s,
            self.f(OZ) + (h - 1) as f32 * s,
        );
        let near = 2.0 * s;
        let mut light = 1.0f32;
        for i in 0..PENUMBRA_SAMPLES {
            // Точки чаще у начала: полутень у подножия видна лучше.
            let f = (i as f32 + 1.0) / PENUMBRA_SAMPLES as f32;
            let t = near * (far / near).max(1.0).powf(f);
            let p = [
                from[0] + dir[0] * t,
                from[1] + dir[1] * t,
                from[2] + dir[2] * t,
            ];
            if p[1] > self.f(YMAX) {
                break;
            }
            if p[0] < self.f(OX) || p[2] < self.f(OZ) || p[0] > x1 || p[2] > z1 {
                continue;
            }
            // Высота над землёй; в вырезе — не меньше, чем до его стенки.
            let clear = (p[1] - self.height(p[0], p[2])).max(-self.cut_distance(p));
            light = light.min(k * clear / t);
        }
        let light = light.clamp(0.0, 1.0);
        light * light * (3.0 - 2.0 * light)
    }

    /// Наименьшая высота земли.
    pub fn lowest(&self) -> f32 {
        self.f(YMIN)
    }
}

/// Точек полутени вдоль луча к свету.
pub const PENUMBRA_SAMPLES: u32 = 24;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::height::{HeightDesc, LayerRule};

    fn hills(chunks: u32) -> HeightMap {
        let d: HeightDesc = ron::from_str(&format!(
            "(chunks: ({chunks}, {chunks}), shape: Noise(seed: 11, base: -4.0, height: 45.0, scale: 70.0))"
        ))
        .unwrap();
        let rules = vec![
            LayerRule {
                below: 1.5,
                ..LayerRule::default()
            },
            LayerRule {
                slope: [32.0, 90.0],
                ..LayerRule::default()
            },
            LayerRule::default(),
        ];
        HeightMap::new(&d, rules).unwrap()
    }

    /// Луч мелкими шагами: первая точка под землёй, уточнённая делением пополам.
    fn brute(map: &HeightMap, from: [f32; 3], dir: [f32; 3], limit: f32) -> Option<f32> {
        let [w, h] = map.size();
        let [ox, oz] = map.origin();
        let inside = |x: f32, z: f32| {
            x >= ox && z >= oz && x <= ox + w - map.step() && z <= oz + h - map.step()
        };
        let at = |t: f32| {
            [
                from[0] + dir[0] * t,
                from[1] + dir[1] * t,
                from[2] + dir[2] * t,
            ]
        };
        // Земля — между самой низкой точкой карты (и вырезов) и поверхностью (боков у
        // неё нет), кроме пустоты вырезов.
        let low = map
            .cuts()
            .iter()
            .map(|c| c.bounds().0[1])
            .fold(map.range()[0], f32::min);
        let under = |t: f32| {
            let p = at(t);
            inside(p[0], p[2])
                && p[1] <= map.height(p[0], p[2])
                && p[1] >= low - 0.01
                && crate::cuts_distance(map.cuts(), p) >= 0.0
        };
        let dt = 0.02;
        let mut t = 0.0;
        while t < limit {
            if under(t + dt) {
                let (mut a, mut b) = (t, t + dt);
                for _ in 0..30 {
                    let m = 0.5 * (a + b);
                    if under(m) { b = m } else { a = m }
                }
                return Some(b);
            }
            t += dt;
        }
        None
    }

    fn norm(v: [f32; 3]) -> [f32; 3] {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        v.map(|c| c / l)
    }

    /// Мт.5: копия нетронутых высот не меняется от правок, а без неё нетронутая высота —
    /// нынешняя. Перестройка раздела (кисть по карте без маски) копию сохраняет.
    #[test]
    fn untouched_heights_stay_after_digging() {
        let mut map = hills(2);
        let plain = TerrainRays::new(&map, &[5, 6, 7], 1 << 21);
        assert_eq!(plain.words[UNTOUCHED], 0);
        let mut rays = TerrainRays::with_untouched(&map, &map, &[5, 6, 7], 1 << 22);
        assert_eq!(rays.stride, 1);
        let [x, z] = map.point_xz(40, 50);
        let before = rays.height(x, z);
        assert_eq!(rays.untouched_height(x, z), before);
        // Яма в 1,5 м: точка и соседи ниже.
        for (i, j) in [(40, 50), (41, 50), (40, 51), (39, 50), (40, 49)] {
            let y = map.point(i, j);
            map.set_point(i as usize, j as usize, y - 1.5);
        }
        let dirty = map.take_dirty();
        rays.update(&map, &dirty);
        assert!((rays.height(x, z) - (before - 1.5)).abs() < 1e-4);
        assert_eq!(rays.untouched_height(x, z), before);
        // Кисть на карте без маски — раздел собирается заново, копия та же.
        map.paint(x, z, 2.0, Some(1));
        let dirty = map.take_dirty();
        rays.update(&map, &dirty);
        assert_ne!(rays.words[MASK], 0);
        assert_eq!(rays.untouched_height(x, z), before);
        assert_eq!(plain.untouched_height(x, z), plain.height(x, z));
    }

    #[test]
    fn words_hold_heights_pyramid_and_rules() {
        let map = hills(2);
        let rays = TerrainRays::new(&map, &[5, 6, 7], 1 << 21);
        assert_eq!(rays.stride, 1);
        assert_eq!(rays.size(), (256, 256));
        assert_eq!(rays.words[LEVELS], 8, "255 ячеек → 128, 64, …, 1");
        // Наверху пирамиды — самая высокая точка карты.
        assert_eq!(rays.level_max(8, 0, 0), map.range()[1]);
        // Квадрат уровня не ниже любой своей точки.
        for (level, a, b) in [(1u32, 10, 20), (3, 5, 7), (5, 2, 1)] {
            let n = 1 << level;
            for j in b * n..=(b + 1) * n {
                for i in a * n..=(a + 1) * n {
                    assert!(rays.level_max(level, a, b) >= rays.point(i, j));
                }
            }
        }
        for (x, z) in [(3.3, -7.1), (-50.2, 41.9), (60.0, 60.0)] {
            assert_eq!(rays.height(x, z), map.height(x, z));
            let n = rays.normal(x, z);
            let want = map.layer(x, z);
            assert_eq!(rays.material(x, z, n), [5, 6, 7][want], "({x}, {z})");
        }
        // Мало места — каждая вторая точка, шаг вдвое.
        let small = TerrainRays::new(&map, &[5, 6, 7], 40_000);
        assert_eq!(small.stride, 2);
        assert_eq!(small.size(), (128, 128));
        assert!(small.words.len() <= 40_000);
    }

    #[test]
    fn update_after_an_edit_matches_a_fresh_build() {
        for budget in [1 << 21, 40_000] {
            let mut map = hills(2);
            map.take_dirty();
            let mut rays = TerrainRays::new(&map, &[5, 6, 7], budget);
            map.apply(&crate::TerrainEdit::Crater {
                at: [0.3, -20.0],
                radius: 6.0,
                depth: 30.0,
            });
            map.apply(&crate::TerrainEdit::Brush {
                brush: crate::Brush::Raise,
                at: [40.0, 0.0, 41.0],
                radius: 5.0,
                strength: 80.0,
            });
            let dirty = map.take_dirty();
            assert_eq!(dirty, vec![0, 1, 3]);
            rays.update(&map, &dirty);
            let fresh = TerrainRays::new(&map, &[5, 6, 7], budget);
            assert_eq!(rays.stride, fresh.stride);
            // Всё, кроме коробки высот, — слово в слово; коробка не уже настоящей.
            for (k, (a, b)) in rays.words.iter().zip(&fresh.words).enumerate() {
                if k != YMIN && k != YMAX {
                    assert_eq!(a, b, "слово {k}, бюджет {budget}");
                }
            }
            assert_eq!(rays.words.len(), fresh.words.len());
            assert!(rays.f(YMIN) <= fresh.f(YMIN) && rays.f(YMAX) >= fresh.f(YMAX));
            assert_eq!(rays.f(YMAX), fresh.f(YMAX), "горка выше всех вершин");
            // Маска: пятно на неразмеченной карте собирает раздел заново.
            map.paint(10.0, 10.0, 3.0, Some(1));
            let dirty = map.take_dirty();
            rays.update(&map, &dirty);
            assert_eq!(rays, TerrainRays::new(&map, &[5, 6, 7], budget));
            map.paint(10.0, 10.0, 2.0, Some(2));
            let dirty = map.take_dirty();
            rays.update(&map, &dirty);
            let fresh = TerrainRays::new(&map, &[5, 6, 7], budget);
            assert_eq!(
                rays.words[fresh.words[MASK] as usize..],
                fresh.words[fresh.words[MASK] as usize..]
            );
        }
    }

    #[test]
    fn sea_covers_the_low_ground_and_keeps_through_edits_and_cuts() {
        let mut map = hills(2);
        map.take_dirty();
        // Вода на трети высоты холмов: низины залиты, вершины сухие.
        let [lo, hi] = map.range();
        let sea = Sea::new(&crate::SeaDesc {
            level: lo + (hi - lo) / 3.0,
            material: "вода".into(),
            wind: 20.0,
            height: 0.4,
            length: 10.0,
        })
        .unwrap();
        let mut rays = TerrainRays::new(&map, &[5, 6, 7], 1 << 21);
        let plain = rays.clone();
        rays.set_sea(Some(&sea), 9);
        assert_eq!(rays.sea(), Some(sea.clone()));
        // Сверху вниз: где земля ниже воды — вода материалом 9 на её высоте, где выше —
        // земля, как без воды.
        let (mut wet, mut dry) = (0, 0);
        for i in 0..400 {
            let [ox, oz] = map.origin();
            let [sx, sz] = map.size();
            let (x, z) = (
                ox + (0.5 + (i % 20) as f32) * sx / 20.0,
                oz + (0.5 + (i / 20) as f32) * sz / 20.0,
            );
            let hit = rays
                .hit_with_sea([x, 80.0, z], [0.0, -1.0, 0.0], 300.0, 1.5)
                .unwrap();
            let ground = map.height(x, z);
            let water = sea.height(x, z, 1.5, BLUR_PER_METER * hit.t);
            if ground < water - 0.01 {
                wet += 1;
                assert_eq!(hit.material, 9, "({x}, {z})");
                assert!((80.0 - hit.t - water).abs() < 2e-3);
                assert!(hit.normal[1] > 0.7);
            } else if ground > water + 0.01 {
                dry += 1;
                assert_eq!(Some(hit), plain.hit([x, 80.0, z], [0.0, -1.0, 0.0], 300.0));
            }
        }
        assert!(wet > 20 && dry > 20, "вода {wet}, суша {dry}");
        // Луч мимо земли к горизонту встречает море за краем карты.
        let far = rays.hit_with_sea([0.0, 30.0, 0.0], [0.995, -0.0998, 0.0], 2000.0, 0.0);
        assert_eq!(far.map(|h| h.material), Some(9));
        // Вырез и правка не теряют воду; новая сборка (маска кистью) — тоже.
        let mut fresh = map.clone();
        fresh
            .add_cut(crate::Cut::Ball {
                at: [0.0, 5.0, 0.0],
                radius: 3.0,
            })
            .unwrap();
        let chunks = fresh.take_dirty();
        rays.update(&fresh, &chunks);
        assert_eq!(rays.sea(), Some(sea.clone()));
        assert_eq!(rays.words[CUTS], 1);
        let mut expect = TerrainRays::new(&fresh, &[5, 6, 7], 1 << 21);
        expect.set_sea(Some(&sea), 9);
        assert_eq!(rays, expect);
        fresh.paint(10.0, 10.0, 4.0, Some(1));
        let chunks = fresh.take_dirty();
        rays.update(&fresh, &chunks);
        assert_eq!(rays.sea(), Some(sea.clone()));
        assert_eq!(rays.words[CUTS], 1);
        rays.set_sea(None, 0);
        assert_eq!(rays.sea(), None);
        assert_eq!(rays.words[CUTS], 1);
    }

    #[test]
    fn rays_go_through_tunnels_and_hit_cave_walls() {
        let mut map = hills(2);
        // Туннель вдоль x на 4 м под землёй, грот шаром и ниша коробкой.
        let y0 = map.height(-30.0, 5.0) - 4.0;
        let y1 = map.height(30.0, 5.0) - 4.0;
        let tunnel = crate::Cut::Tube {
            from: [-30.0, y0, 5.0],
            to: [30.0, y1, 5.0],
            radius: 2.5,
        };
        map.add_cut(tunnel).unwrap();
        let g = [10.0, map.height(10.0, -30.0) - 6.0, -30.0];
        map.add_cut(crate::Cut::Ball { at: g, radius: 4.0 })
            .unwrap();
        map.add_cut(crate::Cut::Box {
            at: [-40.0, map.height(-40.0, 40.0), 40.0],
            half: [3.0, 2.0, 3.0],
            round: 0.5,
        })
        .unwrap();
        let rays = TerrainRays::new(&map, &[0, 1, 2], 1 << 21);
        // Изнутри туннеля во все стороны и снаружи в его входы и сверху.
        let mut most = 0;
        let mut hits = 0;
        for k in 0..240 {
            let a = k as f32 * 0.913;
            let pitch = ((k % 11) as f32 - 5.0) * 0.17;
            let from = match k % 3 {
                0 => {
                    let f = (k % 17) as f32 / 16.0;
                    [-25.0 + 50.0 * f, y0 + (y1 - y0) * (0.1 + 0.8 * f), 5.0]
                }
                1 => [g[0], g[1], g[2]],
                _ => [
                    -90.0 + (k % 13) as f32 * 14.0,
                    40.0,
                    80.0 - (k % 7) as f32 * 25.0,
                ],
            };
            // Снаружи — только вниз (вверх луч уходит в небо).
            let pitch = if k % 3 == 2 {
                -0.05 - pitch.abs()
            } else {
                pitch
            };
            let dir = norm([a.cos(), pitch, a.sin()]);
            let (got, steps) = rays.ray(from, dir, 300.0);
            most = most.max(steps);
            let want = brute(&map, from, dir, 300.0);
            match (got, want) {
                (Some(g), Some(w)) => {
                    hits += 1;
                    assert!((g - w).abs() < 0.03, "луч {k}: {g} против {w}");
                }
                (None, None) => {}
                _ => panic!("луч {k} из {from:?} по {dir:?}: {got:?} против {want:?}"),
            }
        }
        assert!(hits > 150, "попаданий {hits}");
        assert!(most < MAX_STEPS, "шагов до {most}");
        // Вдоль туннеля из середины: стенка далеко (у конца трубы), а поперёк — на
        // радиусе, нормаль смотрит внутрь пустоты.
        let mid = [0.0, 0.5 * (y0 + y1), 5.0];
        let side = rays.hit(mid, [0.0, 0.0, 1.0], 50.0).unwrap();
        assert!((side.t - 2.5).abs() < 0.01, "{}", side.t);
        assert!(side.normal[2] < -0.99, "{:?}", side.normal);
        let along = rays.ray(mid, norm([60.0, y1 - y0, 0.0]), 100.0).0;
        assert!(along.is_none_or(|t| t > 29.0), "{along:?}");
        // В гроте свет сверху не проходит, у края туннеля — проходит в полутени.
        assert_eq!(rays.light(g, [0.0, 1.0, 0.0], 200.0, 8.0), 0.0);
        // Обновление с новым вырезом — как сборка заново.
        let mut fresh = rays.clone();
        map.take_dirty();
        map.add_cut(crate::Cut::Ball {
            at: [0.0, map.height(0.0, 0.0), 0.0],
            radius: 2.0,
        })
        .unwrap();
        let dirty = map.take_dirty();
        assert!(!dirty.is_empty());
        fresh.update(&map, &dirty);
        assert_eq!(fresh, TerrainRays::new(&map, &[0, 1, 2], 1 << 21));
    }

    #[test]
    fn ray_meets_the_ground_where_fine_steps_do() {
        let map = hills(2);
        let rays = TerrainRays::new(&map, &[0, 1, 2], 1 << 21);
        let mut most = 0;
        let mut hits = 0;
        // Лучи глаза сверху-сбоку во все стороны, пологие и крутые.
        for k in 0..200 {
            let a = k as f32 * 0.731;
            let pitch = -0.05 - (k % 9) as f32 * 0.09;
            let from = [
                -90.0 + (k % 13) as f32 * 7.0,
                30.0 + (k % 5) as f32 * 4.0,
                80.0 - (k % 7) as f32 * 9.0,
            ];
            let dir = norm([a.cos(), pitch, a.sin()]);
            let (got, steps) = rays.ray(from, dir, 400.0);
            most = most.max(steps);
            let want = brute(&map, from, dir, 400.0);
            match (got, want) {
                (Some(g), Some(w)) => {
                    hits += 1;
                    assert!((g - w).abs() < 0.03, "луч {k}: {g} против {w}");
                }
                (None, None) => {}
                _ => panic!("луч {k}: {got:?} против {want:?}"),
            }
        }
        assert!(hits > 40, "попаданий {hits}");
        assert!(most < MAX_STEPS / 2, "шагов до {most}");
        // Луч вверх и луч мимо карты.
        assert_eq!(rays.ray([0.0, 30.0, 0.0], [0.0, 1.0, 0.0], 100.0).0, None);
        assert_eq!(
            rays.ray([500.0, 10.0, 0.0], [0.0, -1.0, 0.0], 100.0).0,
            None
        );
        // Отвесно вниз — ровно на высоте земли.
        let t = rays
            .ray([3.1, 50.0, -4.7], [0.0, -1.0, 0.0], 100.0)
            .0
            .unwrap();
        assert!((50.0 - t - map.height(3.1, -4.7)).abs() < 1e-3);
    }

    #[test]
    fn hills_shade_the_valleys_behind_them() {
        let map = hills(2);
        let rays = TerrainRays::new(&map, &[0, 1, 2], 1 << 21);
        let sun = norm([0.5, 0.18, -0.3]);
        let (mut lit, mut dark) = (0, 0);
        for j in 0..40 {
            for i in 0..40 {
                let (x, z) = (-60.0 + i as f32 * 3.0, -60.0 + j as f32 * 3.0);
                let y = map.height(x, z);
                let n = map.normal(x, z);
                if n[0] * sun[0] + n[1] * sun[1] + n[2] * sun[2] <= 0.0 {
                    continue;
                }
                let p = [x + n[0] * 0.05, y + n[1] * 0.05, z + n[2] * 0.05];
                let l = rays.light(p, sun, 300.0, 12.0);
                // Свет есть — значит, луч к солнцу и правда не встречает землю.
                if l > 0.0 {
                    assert!(brute(&map, p, sun, 300.0).is_none(), "({x}, {z})");
                }
                if l > 0.99 {
                    lit += 1
                } else if l < 0.01 {
                    dark += 1
                }
            }
        }
        assert!(lit > 300 && dark > 20, "светло {lit}, темно {dark}");
    }
}
