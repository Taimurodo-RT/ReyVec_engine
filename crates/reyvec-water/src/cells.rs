//! Клетки 2D (способ 2): сетка в разрезе (как уровень платформера), в клетке доля воды
//! от 0 до 1. Вода течёт по «трубам» между соседними клетками, как высотное поле 3D
//! (Mei и др., 2007), только сетка стоит вертикально: поток в трубе разгоняется разницей
//! напора и помнит скорость, поэтому прорыв плотины бежит волной, а не расползается.
//!
//! Напор клетки — высота, до которой поднялась бы вода в трубке, вставленной в клетку:
//! `строка + своя вода + вода над ней сплошным столбом`. У всей спокойной воды одного
//! водоёма напор одинаковый — уровень поверхности, поэтому сообщающиеся сосуды
//! выравниваются, а вода в узком колене поднимается вверх. Свободное падение выходит
//! само: под водой пустая клетка с напором ниже на целую клетку.
//!
//! Объём сохраняется точно: что ушло через сторону клетки, пришло в соседнюю. Сетка
//! делится на куски 32 × 32: кусок, где вода полсекунды не двигалась (и вокруг тоже),
//! спит и не считается. Строка `j = 0` — нижняя.

use crate::ripples::Ripples;
use crate::save;
use crate::{Sample, Slice, Stats};

const G: f32 = 9.81;
/// Трение в трубах, доля потока за секунду.
const FRICTION: f32 = 1.0;
/// Трение вверх-вниз сильнее: колебания сжатия в столбе — не волны, их надо гасить.
const FRICTION_UP: f32 = 6.0;
/// Тоньше — сухо.
const MIN_MASS: f32 = 1e-4;
/// Мокрая клетка: вода над ней давит на неё.
const WET: f32 = 0.01;
/// Вбок в сухую клетку вода не идёт, пока напор не выше на столько (доля клетки):
/// иначе тонкая плёнка растекается без конца.
const FILM: f32 = 0.02;
/// Жёсткость сжатия: напор лишней воды сверх полной клетки, во столько раз выше.
const STIFF: f32 = 100.0;
/// Сторона куска сна, клеток.
const CHUNK: usize = 32;
/// Шагов покоя до сна куска.
const SLEEP_STEPS: u8 = 30;
/// Изменение доли за шаг меньше этого — покой.
const STILL_EPS: f32 = 2e-5;
/// Подшагов за шаг больше этого не бывает (глубокая вода).
const MAX_SUBSTEPS: u32 = 16;

#[derive(Clone, Debug)]
pub struct Cells {
    w: usize,
    h: usize,
    cell: f32,
    origin: [f32; 2],
    solid: Vec<bool>,
    mass: Vec<f32>,
    /// Потоки из клетки влево, вправо, вниз и вверх, клеток воды в секунду (не меньше
    /// нуля; встречный поток — у соседа).
    out: Vec<[f32; 4]>,
    chunks: [usize; 2],
    /// Сколько ещё шагов кусок не спит.
    awake: Vec<u8>,
    sources: Vec<usize>,
    sinks: Vec<usize>,
    /// Клеток воды в секунду из каждого родника.
    source_rate: f32,
    last_awake: usize,
    last_substeps: u32,
    /// Поле по клеткам (10.9, зоны сцены): во сколько раз тяжесть и ускорение ветра
    /// (единиц/с²) вбок и вверх. Пусто — везде обычная тяжесть без ветра.
    field: Vec<[f32; 3]>,
    /// Рябь по столбцам клеток (10.10): всплески поверх течения, только для вида и
    /// поверхности в [`Cells::sample`].
    ripples: Ripples,
}

impl Cells {
    /// Пустая сетка `w × h` клеток со стороной `cell`, левый нижний угол в `origin`.
    pub fn new(origin: [f32; 2], cell: f32, w: usize, h: usize) -> Self {
        let chunks = [w.div_ceil(CHUNK), h.div_ceil(CHUNK)];
        Cells {
            w,
            h,
            cell,
            origin,
            solid: vec![false; w * h],
            mass: vec![0.0; w * h],
            out: vec![[0.0; 4]; w * h],
            chunks,
            awake: vec![SLEEP_STEPS; chunks[0] * chunks[1]],
            sources: Vec::new(),
            sinks: Vec::new(),
            source_rate: 20.0,
            last_awake: 0,
            last_substeps: 0,
            field: Vec::new(),
            ripples: Ripples::new(origin[0] + cell * 0.5, cell, w),
        }
    }

    /// Сетка по рисунку: `#` стена, `~` вода, `.` пусто, `S` родник, `O` сток. Строки
    /// сверху вниз, одной длины.
    pub fn from_picture(at: (f32, f32), cell: f32, rows: &[String]) -> Result<Self, String> {
        let h = rows.len();
        let w = rows.first().map_or(0, |r| r.chars().count());
        if w == 0 || h == 0 {
            return Err("вода Cells: пустой рисунок".into());
        }
        if !cell.is_finite() || cell <= 0.0 {
            return Err(format!("вода Cells: клетка {cell} — нужна больше нуля"));
        }
        let mut c = Cells::new([at.0, at.1], cell, w, h);
        for (row, line) in rows.iter().enumerate() {
            if line.chars().count() != w {
                return Err(format!(
                    "вода Cells: строка {} длиной {}, а первая {w}",
                    row + 1,
                    line.chars().count()
                ));
            }
            let j = h - 1 - row;
            for (i, ch) in line.chars().enumerate() {
                match ch {
                    '#' => c.set_solid(i, j, true),
                    '~' => c.set_water(i, j, 1.0),
                    '.' => {}
                    'S' => c.add_source(i, j),
                    'O' => c.add_sink(i, j),
                    other => {
                        return Err(format!(
                            "вода Cells: знак «{other}» в строке {} — бывают # ~ . S O",
                            row + 1
                        ));
                    }
                }
            }
        }
        Ok(c)
    }

    pub fn size(&self) -> [usize; 2] {
        [self.w, self.h]
    }

    /// Левый нижний угол сетки и сторона клетки.
    pub fn origin(&self) -> [f32; 2] {
        self.origin
    }

    pub fn cell(&self) -> f32 {
        self.cell
    }

    fn idx(&self, i: usize, j: usize) -> usize {
        j * self.w + i
    }

    fn wake(&mut self, i: usize, j: usize) {
        let (ci, cj) = (i / CHUNK, j / CHUNK);
        for b in cj.saturating_sub(1)..=(cj + 1).min(self.chunks[1] - 1) {
            for a in ci.saturating_sub(1)..=(ci + 1).min(self.chunks[0] - 1) {
                self.awake[b * self.chunks[0] + a] = SLEEP_STEPS;
            }
        }
    }

    /// Стена в клетке (земля, камень). Вода в ней пропадает.
    pub fn set_solid(&mut self, i: usize, j: usize, solid: bool) {
        let k = self.idx(i, j);
        self.solid[k] = solid;
        if solid {
            self.mass[k] = 0.0;
            self.out[k] = [0.0; 4];
        }
        self.wake(i, j);
    }

    /// Стена, которая въезжает в воду (шлюз, 10.12): вода из клетки не пропадает, а
    /// выдавливается в ближнюю свободную клетку выше (или сбоку).
    pub fn block(&mut self, i: usize, j: usize) {
        let k = self.idx(i, j);
        let m = self.mass[k];
        self.set_solid(i, j, true);
        if m <= 0.0 {
            return;
        }
        let free = (j + 1..self.h)
            .map(|y| (i, y))
            .chain([(i.wrapping_sub(1), j), (i + 1, j)])
            .filter(|&(x, y)| x < self.w && y < self.h)
            .find(|&(x, y)| !self.solid[self.idx(x, y)]);
        if let Some((x, y)) = free {
            let to = self.idx(x, y);
            self.mass[to] += m;
            self.wake(x, y);
        }
    }

    /// Клетка под точкой (метры), если она в сетке.
    pub fn cell_at(&self, at: [f32; 2]) -> Option<(usize, usize)> {
        let f = [
            (at[0] - self.origin[0]) / self.cell,
            (at[1] - self.origin[1]) / self.cell,
        ];
        (f[0] >= 0.0 && f[1] >= 0.0)
            .then(|| (f[0] as usize, f[1] as usize))
            .filter(|&(i, j)| i < self.w && j < self.h)
    }

    /// Забрать до `area` м² воды у точки `at` (насос, 10.12): из её клетки и соседних
    /// (сначала сама, потом снизу и с боков). Возвращает, сколько забрано.
    pub fn take(&mut self, at: [f32; 2], area: f32) -> f32 {
        let Some((i, j)) = self.cell_at(at) else {
            return 0.0;
        };
        let per = self.cell * self.cell;
        let mut want = area / per;
        let near = [(0isize, 0isize), (0, -1), (-1, 0), (1, 0), (0, 1)];
        for (di, dj) in near {
            let (Some(x), Some(y)) = (i.checked_add_signed(di), j.checked_add_signed(dj)) else {
                continue;
            };
            if x >= self.w || y >= self.h || want <= 0.0 {
                continue;
            }
            let k = self.idx(x, y);
            if self.solid[k] {
                continue;
            }
            let got = self.mass[k].min(want);
            self.mass[k] -= got;
            want -= got;
            self.wake(x, y);
        }
        area - want.max(0.0) * per
    }

    /// Добавить `area` м² воды в клетку под точкой `at` (насос, 10.12). Возвращает,
    /// сколько добавлено (в стену — ничего).
    pub fn give(&mut self, at: [f32; 2], area: f32) -> f32 {
        let Some((i, j)) = self.cell_at(at) else {
            return 0.0;
        };
        let k = self.idx(i, j);
        if self.solid[k] || area <= 0.0 {
            return 0.0;
        }
        self.mass[k] += area / (self.cell * self.cell);
        self.wake(i, j);
        area
    }

    pub fn is_solid(&self, i: usize, j: usize) -> bool {
        self.solid[self.idx(i, j)]
    }

    /// Доля воды в клетке (1 — полная; под напором ненадолго бывает больше).
    pub fn water(&self, i: usize, j: usize) -> f32 {
        self.mass[self.idx(i, j)]
    }

    pub fn set_water(&mut self, i: usize, j: usize, amount: f32) {
        let k = self.idx(i, j);
        if !self.solid[k] {
            self.mass[k] = amount.max(0.0);
            self.wake(i, j);
        }
    }

    /// Поле в клетке (10.9): тяжесть в `gravity` раз (не меньше 0,05) и ветер или
    /// течение `wind` (единиц/с²), которые тянут воду. Будит клетку.
    pub fn set_field(&mut self, i: usize, j: usize, gravity: f32, wind: [f32; 2]) {
        let v = [gravity.max(0.05), wind[0], wind[1]];
        let k = self.idx(i, j);
        if self.field.is_empty() {
            if v == [1.0, 0.0, 0.0] {
                return;
            }
            self.field = vec![[1.0, 0.0, 0.0]; self.w * self.h];
        }
        if self.field[k] != v {
            self.field[k] = v;
            self.wake(i, j);
        }
    }

    /// Родник: каждую секунду добавляет воды на `source_rate` клеток.
    pub fn add_source(&mut self, i: usize, j: usize) {
        let k = self.idx(i, j);
        self.sources.push(k);
        self.wake(i, j);
    }

    /// Сток: вода в клетке пропадает.
    pub fn add_sink(&mut self, i: usize, j: usize) {
        let k = self.idx(i, j);
        self.sinks.push(k);
        self.wake(i, j);
    }

    /// Сколько клеток воды в секунду даёт родник.
    pub fn set_source_rate(&mut self, rate: f32) {
        self.source_rate = rate.max(0.0);
    }

    /// Прямоугольник кусков `[a0, a1) × [b0, b1)` в клетках.
    fn chunk_cells(&self, c: usize) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let (ci, cj) = (c % self.chunks[0], c / self.chunks[0]);
        (
            ci * CHUNK..((ci + 1) * CHUNK).min(self.w),
            cj * CHUNK..((cj + 1) * CHUNK).min(self.h),
        )
    }

    /// Шаг воды на `dt` секунд: подшаги, пока волна сжатия (`√(g·STIFF·клетка)`) и
    /// самый быстрый поток за подшаг проходят не больше половины клетки.
    pub fn step(&mut self, dt: f32) {
        self.step_flow(dt);
        self.step_ripples(dt);
    }

    fn step_flow(&mut self, dt: f32) {
        let [cw, ch] = self.chunks;
        for k in self.sources.clone() {
            if !self.solid[k] {
                self.mass[k] += self.source_rate * dt;
                self.wake(k % self.w, k / self.w);
            }
        }
        let active: Vec<usize> = (0..cw * ch).filter(|&c| self.awake[c] > 0).collect();
        // Куски, где меняется вода: считающиеся и соседние (вода переходит через край).
        let mut touched = vec![false; cw * ch];
        for &c in &active {
            let (ci, cj) = (c % cw, c / cw);
            for b in cj.saturating_sub(1)..=(cj + 1).min(ch - 1) {
                for a in ci.saturating_sub(1)..=(ci + 1).min(cw - 1) {
                    touched[b * cw + a] = true;
                }
            }
        }
        let touched: Vec<usize> = (0..cw * ch).filter(|&c| touched[c]).collect();
        let mut fastest: f32 = 0.0;
        for &c in &active {
            let (xs, ys) = self.chunk_cells(c);
            for j in ys {
                let row = j * self.w;
                for f in &self.out[row + xs.start..row + xs.end] {
                    fastest = fastest.max(f[0].max(f[1]).max(f[2]).max(f[3]));
                }
            }
        }
        // Сильная тяжесть в зоне — волна сжатия быстрее.
        let heavy = self.field.iter().fold(1.0f32, |a, f| a.max(f[0]));
        let wave = (G * heavy * (STIFF + 1.0) * self.cell).sqrt() / self.cell + fastest;
        let n = ((wave * dt / 0.5).ceil() as u32).clamp(1, MAX_SUBSTEPS);
        let sub = dt / n as f32;
        let mut change = vec![0.0f32; touched.len()];
        for _ in 0..n {
            self.substep(sub, &active, &touched, &mut change);
        }
        self.last_substeps = n;
        for &k in &self.sinks {
            self.mass[k] = 0.0;
        }
        // Кто двигался — будит себя и соседей; уснувшим кускам — нулевые потоки.
        for a in &mut self.awake {
            *a = a.saturating_sub(1);
        }
        self.last_awake = active
            .iter()
            .map(|&c| {
                let (xs, ys) = self.chunk_cells(c);
                xs.len() * ys.len()
            })
            .sum();
        for (t, &c) in touched.iter().enumerate() {
            if change[t] > STILL_EPS {
                let (ci, cj) = (c % cw, c / cw);
                for b in cj.saturating_sub(1)..=(cj + 1).min(ch - 1) {
                    for a in ci.saturating_sub(1)..=(ci + 1).min(cw - 1) {
                        self.awake[b * cw + a] = SLEEP_STEPS;
                    }
                }
            }
        }
        for &c in &touched {
            if self.awake[c] == 0 {
                let (xs, ys) = self.chunk_cells(c);
                for j in ys {
                    let row = j * self.w;
                    self.out[row + xs.start..row + xs.end].fill([0.0; 4]);
                }
            }
        }
    }

    /// Напор: высота воды в клетке, а сверх полной — сжатие, тугое (в `STIFF` раз).
    fn head(m: f32, j: usize) -> f32 {
        j as f32 + m.min(1.0) + STIFF * (m - 1.0).max(0.0)
    }

    fn substep(&mut self, dt: f32, active: &[usize], touched: &[usize], change: &mut [f32]) {
        let w = self.w;
        let keep = (1.0 - FRICTION * dt).max(0.0);
        let keep_up = (1.0 - FRICTION_UP * dt).max(0.0);
        let push = G / self.cell * dt;
        // Потоки из клетки: разгон разницей напора, трение; не больше, чем в ней есть.
        for &c in active {
            let (xs, ys) = self.chunk_cells(c);
            for j in ys {
                for i in xs.clone() {
                    let k = j * w + i;
                    let m = self.mass[k];
                    if self.solid[k] || m < MIN_MASS {
                        self.out[k] = [0.0; 4];
                        continue;
                    }
                    let h = Self::head(m, j);
                    let mut f = self.out[k];
                    // Поле зоны: тяжесть множит разницу напора, ветер добавляет наклон
                    // (ускорение / g — напор на клетку).
                    let [gk, ax, ay] = self.field.get(k).copied().unwrap_or([1.0, 0.0, 0.0]);
                    let (ax, ay) = (ax / G, ay / G);
                    let side = |n: usize, old: f32, tilt: f32| {
                        if self.solid[n] {
                            return 0.0;
                        }
                        let o = self.mass[n];
                        let mut dh = h - Self::head(o, j);
                        // В сухую клетку — только с запасом напора.
                        if o < WET {
                            dh -= FILM;
                        }
                        let section = (0.5 * (m + o)).min(1.0);
                        (old * keep + push * section * (gk * dh + tilt)).max(0.0)
                    };
                    f[0] = if i > 0 { side(k - 1, f[0], -ax) } else { 0.0 };
                    f[1] = if i + 1 < w {
                        side(k + 1, f[1], ax)
                    } else {
                        0.0
                    };
                    f[2] = if j > 0 && !self.solid[k - w] {
                        let dh = h - Self::head(self.mass[k - w], j - 1);
                        (f[2] * keep_up + push * (gk * dh - ay)).max(0.0)
                    } else {
                        0.0
                    };
                    f[3] = if j + 1 < self.h && !self.solid[k + w] {
                        let dh = h - Self::head(self.mass[k + w], j + 1);
                        (f[3] * keep_up + push * (gk * dh + ay)).max(0.0)
                    } else {
                        0.0
                    };
                    let total = (f[0] + f[1] + f[2] + f[3]) * dt;
                    if total > m {
                        let s = m / total;
                        for v in &mut f {
                            *v *= s;
                        }
                    }
                    self.out[k] = f;
                }
            }
        }
        // Вода: пришло минус ушло.
        for (t, &c) in touched.iter().enumerate() {
            let (xs, ys) = self.chunk_cells(c);
            let mut most: f32 = 0.0;
            for j in ys {
                for i in xs.clone() {
                    let k = j * w + i;
                    if self.solid[k] {
                        continue;
                    }
                    let f = self.out[k];
                    let mut net = -(f[0] + f[1] + f[2] + f[3]);
                    if i > 0 {
                        net += self.out[k - 1][1];
                    }
                    if i + 1 < w {
                        net += self.out[k + 1][0];
                    }
                    if j > 0 {
                        net += self.out[k - w][3];
                    }
                    if j + 1 < self.h {
                        net += self.out[k + w][2];
                    }
                    let d = net * dt;
                    let mut m = (self.mass[k] + d).max(0.0);
                    if m < MIN_MASS && net <= 0.0 {
                        m = 0.0;
                    }
                    self.mass[k] = m;
                    most = most.max(d.abs());
                }
            }
            change[t] += most;
        }
    }

    pub fn sample(&self, at: [f32; 3]) -> Option<Sample> {
        let fx = (at[0] - self.origin[0]) / self.cell;
        let fy = (at[1] - self.origin[1]) / self.cell;
        if !(fx >= 0.0 && fy >= 0.0) {
            return None;
        }
        let (i, j) = (fx as usize, fy as usize);
        if i >= self.w || j >= self.h {
            return None;
        }
        let k = self.idx(i, j);
        let m = self.mass[k].min(1.0);
        if self.solid[k] || m < 0.01 || fy - j as f32 >= m {
            return None;
        }
        // Поверхность: вверх по полным клеткам столба.
        let mut top = j;
        while self.mass[self.idx(i, top)] >= 0.99
            && top + 1 < self.h
            && !self.solid[self.idx(i, top + 1)]
            && self.mass[self.idx(i, top + 1)] >= 0.01
        {
            top += 1;
        }
        let mut surface =
            self.origin[1] + (top as f32 + self.mass[self.idx(i, top)].min(1.0)) * self.cell;
        if self.open_above(i, top) {
            surface += self.ripples.at(i);
        }
        // Течение: средний поток через стороны клетки, делённый на воду в ней.
        let f = self.out[k];
        let from_l = if i > 0 { self.out[k - 1][1] } else { 0.0 };
        let from_r = if i + 1 < self.w {
            self.out[k + 1][0]
        } else {
            0.0
        };
        let from_d = if j > 0 { self.out[k - self.w][3] } else { 0.0 };
        let from_u = if j + 1 < self.h {
            self.out[k + self.w][2]
        } else {
            0.0
        };
        let speed = self.cell / m.max(0.1);
        let flow = [
            0.5 * (from_l - f[0] + f[1] - from_r) * speed,
            0.5 * (from_d - f[2] + f[3] - from_u) * speed,
            0.0,
        ];
        Some(Sample {
            surface,
            depth: surface - at[1],
            flow,
        })
    }

    /// Над клеткой `(i, j)` воздух (не стена и не край сетки): поверхность там открыта,
    /// по ней бежит рябь.
    fn open_above(&self, i: usize, j: usize) -> bool {
        j + 1 < self.h && !self.solid[self.idx(i, j + 1)]
    }

    /// Рябь идёт (не спит).
    pub fn rippling(&self) -> bool {
        self.ripples.active()
    }

    /// Толкнуть поверхность в `x` со скоростью `speed` (вниз — меньше 0), 10.10.
    pub fn splash(&mut self, x: f32, speed: f32) {
        self.ripples.splash(x, speed);
    }

    /// Шаг ряби: сухие столбцы — стенки, от них волна отражается.
    fn step_ripples(&mut self, dt: f32) {
        if !self.ripples.active() {
            return;
        }
        let (w, h) = (self.w, self.h);
        let dry: Vec<bool> = (0..w)
            .map(|i| (0..h).all(|j| self.solid[j * w + i] || self.mass[j * w + i] < 0.01))
            .collect();
        self.ripples.step(dt, &|i| dry[i]);
    }

    /// Вода для рисования гладко (10.10): по столбцу каждый сплошной кусок воды —
    /// срез; верх открытого куска сглажен с соседним столбцом (угол — середина двух
    /// верхов, если они ближе полутора клеток) и поднят рябью.
    pub fn slices(&self, out: &mut Vec<Slice>) {
        // Куски по столбцам: низ, верх, открыт ли верх.
        let mut runs: Vec<Vec<(f32, f32, bool)>> = vec![Vec::new(); self.w];
        for (i, col) in runs.iter_mut().enumerate() {
            let mut j = 0;
            while j < self.h {
                let wet = |j: usize| {
                    let k = j * self.w + i;
                    !self.solid[k] && self.mass[k] >= 0.01
                };
                if !wet(j) {
                    j += 1;
                    continue;
                }
                let start = j;
                while j + 1 < self.h && wet(j + 1) {
                    j += 1;
                }
                let open = self.open_above(i, j);
                let mut top =
                    self.origin[1] + (j as f32 + self.mass[j * self.w + i].min(1.0)) * self.cell;
                let bottom = self.origin[1] + start as f32 * self.cell;
                if open {
                    top = (top + self.ripples.at(i)).max(bottom);
                }
                col.push((bottom, top, open));
                j += 1;
            }
        }
        // Верх соседнего столбца, к которому прилегает открытый верх: ближайший по высоте.
        let near = |i: usize, top: f32| -> Option<f32> {
            runs[i]
                .iter()
                .filter(|r| r.2 && (r.1 - top).abs() < 1.5 * self.cell)
                .map(|r| r.1)
                .min_by(|a, b| (a - top).abs().total_cmp(&(b - top).abs()))
        };
        for (i, col) in runs.iter().enumerate() {
            let x0 = self.origin[0] + i as f32 * self.cell;
            for &(bottom, top, open) in col {
                let mut corners = [top, top];
                if open {
                    if let Some(l) = i.checked_sub(1).and_then(|l| near(l, top)) {
                        corners[0] = (0.5 * (top + l)).max(bottom);
                    }
                    if let Some(r) = (i + 1 < self.w).then(|| near(i + 1, top)).flatten() {
                        corners[1] = (0.5 * (top + r)).max(bottom);
                    }
                }
                out.push(Slice {
                    x: [x0, x0 + self.cell],
                    bottom,
                    top: corners,
                    open,
                });
            }
        }
    }

    /// Вода для рисования: по столбцу каждый сплошной кусок воды — прямоугольник
    /// `[x0, y0, x1, y1]` в метрах (верх — по доле верхней клетки).
    pub fn rects(&self, out: &mut Vec<[f32; 4]>) {
        for i in 0..self.w {
            let x0 = self.origin[0] + i as f32 * self.cell;
            let mut j = 0;
            while j < self.h {
                let wet = |j: usize| {
                    let k = j * self.w + i;
                    !self.solid[k] && self.mass[k] >= 0.01
                };
                if !wet(j) {
                    j += 1;
                    continue;
                }
                let start = j;
                while j + 1 < self.h && wet(j + 1) {
                    j += 1;
                }
                let top = j as f32 + self.mass[j * self.w + i].min(1.0);
                out.push([
                    x0,
                    self.origin[1] + start as f32 * self.cell,
                    x0 + self.cell,
                    self.origin[1] + top * self.cell,
                ]);
                j += 1;
            }
        }
    }

    pub fn stats(&self) -> Stats {
        Stats {
            cells: self.w * self.h,
            awake: self.last_awake,
            volume: self.mass.iter().map(|&m| f64::from(m)).sum::<f64>()
                * f64::from(self.cell)
                * f64::from(self.cell),
            substeps: self.last_substeps,
        }
    }

    /// Сколько кусков не спит сейчас.
    pub fn awake_chunks(&self) -> usize {
        self.awake.iter().filter(|&&a| a > 0).count()
    }

    pub(crate) fn save(&self) -> Vec<u8> {
        save::write(save::CELLS, &[self.w, self.h], &self.mass)
    }

    pub(crate) fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
        let v = save::read(bytes, save::CELLS, [self.w, self.h])?;
        for (k, m) in v.into_iter().enumerate() {
            let m = if self.solid[k] { 0.0 } else { m.max(0.0) };
            self.mass[k] = m;
        }
        self.out.fill([0.0; 4]);
        self.awake.fill(SLEEP_STEPS);
        Ok(())
    }
}

#[cfg(test)]
mod field_tests {
    use super::*;

    /// Бассейн 40 × 12 клеток в рамке, налит наполовину.
    fn pool() -> Cells {
        let (w, h) = (40, 12);
        let mut c = Cells::new([0.0, 0.0], 0.05, w, h);
        for i in 0..w {
            c.set_solid(i, 0, true);
        }
        for j in 0..h {
            c.set_solid(0, j, true);
            c.set_solid(w - 1, j, true);
        }
        for j in 1..6 {
            for i in 1..w - 1 {
                c.set_water(i, j, 1.0);
            }
        }
        c
    }

    fn column(c: &Cells, i: usize) -> f32 {
        (1..c.h).map(|j| c.water(i, j).min(1.0)).sum()
    }

    #[test]
    fn wind_zone_piles_water_to_one_side() {
        let mut c = pool();
        let total: f32 = c.mass.iter().sum();
        // Ветер вправо в 0,3 тяжести по всему бассейну.
        for j in 0..c.h {
            for i in 0..c.w {
                c.set_field(i, j, 1.0, [0.3 * G, 0.0]);
            }
        }
        for _ in 0..600 {
            c.step(1.0 / 60.0);
        }
        let (left, right) = (column(&c, 2), column(&c, 37));
        // Наклон поверхности — 0,3: на 35 клеток — около 10 клеток разницы, но воды
        // всего 5 рядов, так что слева почти сухо.
        assert!(right - left > 4.0, "слева {left}, справа {right}");
        let after: f32 = c.mass.iter().sum();
        assert!((after - total).abs() < 0.01 * total, "{total} → {after}");
    }

    #[test]
    fn weak_gravity_slows_the_flow_but_keeps_the_level() {
        let run = |gravity: f32, steps: usize| {
            let mut c = pool();
            // Убрали половину воды справа: левая перетекает.
            for j in 1..6 {
                for i in 20..39 {
                    c.set_water(i, j, 0.0);
                }
            }
            for j in 0..c.h {
                for i in 0..c.w {
                    c.set_field(i, j, gravity, [0.0, 0.0]);
                }
            }
            for _ in 0..steps {
                c.step(1.0 / 60.0);
            }
            column(&c, 24)
        };
        let normal = run(1.0, 30);
        let weak = run(0.1, 30);
        assert!(normal > 0.5, "вода не пошла: {normal}");
        assert!(
            weak < normal * 0.7,
            "слабая тяжесть {weak}, обычная {normal}"
        );
        // За долгое время уровень тот же.
        let settled = run(0.1, 60 * 20);
        assert!((settled - 2.5).abs() < 0.3, "{settled}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(c: &Cells) -> f32 {
        c.mass.iter().sum()
    }

    /// Ящик со стенами по краям `w × h`.
    fn tank(w: usize, h: usize) -> Cells {
        let mut c = Cells::new([0.0, 0.0], 0.1, w, h);
        for i in 0..w {
            c.set_solid(i, 0, true);
        }
        for j in 0..h {
            c.set_solid(0, j, true);
            c.set_solid(w - 1, j, true);
        }
        c
    }

    #[test]
    fn dam_break_spreads_flat_and_keeps_the_water() {
        let (w, h) = (66, 40);
        let mut c = tank(w, h);
        for j in 1..21 {
            for i in 1..11 {
                c.set_water(i, j, 1.0);
            }
        }
        let start = total(&c);
        for _ in 0..1200 {
            c.step(1.0 / 60.0);
        }
        // Пропадают только плёнки тоньше 0,0001 клетки: доли процента.
        assert!((total(&c) - start).abs() < 0.1, "{} → {}", start, total(&c));
        // 200 клеток воды на 64 клетки дна — чуть больше трёх слоёв. Уровень ровный.
        let level = |i: usize| (1..h).map(|j| c.water(i, j).min(1.0)).sum::<f32>();
        let (a, b) = (level(2), level(w - 3));
        assert!((a - b).abs() < 0.2, "слева {a}, справа {b}");
        assert!((a - 3.1).abs() < 0.3, "уровень {a}");
        // Течение в покое почти нулевое, точка у дна в воде.
        let s = c.sample([3.25, 0.15, 0.0]).expect("у дна вода");
        assert!(s.depth > 0.2 && s.depth < 0.35, "{s:?}");
        assert!(s.flow[0].abs() < 0.05, "{s:?}");
    }

    #[test]
    fn communicating_vessels_level_out() {
        // U-трубка: перегородка до верха, снизу проход. Вода налита в левое колено.
        let (w, h) = (21, 30);
        let mut c = tank(w, h);
        for j in 4..h {
            c.set_solid(10, j, true);
        }
        for j in 1..25 {
            for i in 1..10 {
                c.set_water(i, j, 1.0);
            }
        }
        let level = |c: &Cells, range: std::ops::Range<usize>| {
            let n = range.len() as f32;
            range
                .map(|i| (1..h).map(|j| c.water(i, j).min(1.0)).sum::<f32>())
                .sum::<f32>()
                / n
        };
        // За 10 с вода через проход под перегородкой поднимается во втором колене
        // до того же уровня.
        for _ in 0..600 {
            c.step(1.0 / 60.0);
        }
        let (l, r) = (level(&c, 1..10), level(&c, 11..20));
        assert!(r > 10.0 && (l - r).abs() < 0.1, "слева {l}, справа {r}");
    }

    #[test]
    fn calm_water_falls_asleep_and_wakes_on_change() {
        let mut c = tank(100, 64);
        for j in 1..5 {
            for i in 1..99 {
                c.set_water(i, j, 1.0);
            }
        }
        for _ in 0..600 {
            c.step(1.0 / 60.0);
        }
        assert_eq!(c.awake_chunks(), 0, "спокойная вода должна уснуть");
        assert_eq!(c.stats().awake, 0);
        let before = c.water(50, 1);
        c.set_solid(50, 1, false);
        c.set_water(50, 20, 1.0);
        assert!(c.awake_chunks() > 0);
        for _ in 0..120 {
            c.step(1.0 / 60.0);
        }
        assert!(c.water(50, 20) < 0.01, "капля упала");
        assert!(before > 0.9);
    }

    #[test]
    fn source_fills_and_sink_drains() {
        let mut c = Cells::from_picture(
            (0.0, 0.0),
            0.1,
            &[
                "#S.......#".into(),
                "#........#".into(),
                "#........#".into(),
                "#........#".into(),
                "##########".into(),
            ],
        )
        .expect("рисунок");
        c.set_source_rate(10.0);
        for _ in 0..120 {
            c.step(1.0 / 60.0);
        }
        let filled = total(&c);
        assert!(filled > 10.0, "{filled}");
        let mut d = Cells::from_picture(
            (0.0, 0.0),
            0.1,
            &[
                "#......#".into(),
                "#~~~~~~#".into(),
                "#~~~~~O#".into(),
                "########".into(),
            ],
        )
        .expect("рисунок");
        for _ in 0..600 {
            d.step(1.0 / 60.0);
        }
        assert!(total(&d) < 0.5, "сток не выпил воду: {}", total(&d));
        let e = Cells::from_picture((0.0, 0.0), 0.1, &["#x#".into()]).expect_err("знак");
        assert!(e.contains("«x»"), "{e}");
    }

    #[test]
    fn sample_finds_the_surface_of_a_column() {
        let mut c = tank(5, 10);
        for j in 1..4 {
            c.set_water(2, j, 1.0);
        }
        c.set_water(2, 4, 0.5);
        // Чтобы вода не растекалась, стены рядом.
        for j in 1..10 {
            c.set_solid(1, j, true);
            c.set_solid(3, j, true);
        }
        let s = c.sample([0.25, 0.12, 0.0]).expect("в воде");
        assert!((s.surface - 0.45).abs() < 1e-5, "{s:?}");
        assert!((s.depth - 0.33).abs() < 1e-5, "{s:?}");
        assert!(c.sample([0.25, 0.46, 0.0]).is_none(), "над поверхностью");
        assert!(c.sample([0.15, 0.2, 0.0]).is_none(), "в стене");
        assert!(c.sample([-1.0, 0.2, 0.0]).is_none(), "вне сетки");
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;

    #[test]
    fn slices_are_smooth_and_splash_ripples_the_cells() {
        // Пол и стенки, вода лесенкой: столбец 1 — 3 клетки, столбец 2 — 3,5, столбец 3 —
        // 4, дальше ровно 4.
        let (w, h) = (20, 10);
        let mut c = Cells::new([0.0, 0.0], 0.1, w, h);
        for i in 0..w {
            c.set_solid(i, 0, true);
        }
        for j in 0..h {
            c.set_solid(0, j, true);
            c.set_solid(w - 1, j, true);
        }
        for i in 1..w - 1 {
            let level: f32 = match i {
                1 => 3.0,
                2 => 3.5,
                _ => 4.0,
            };
            for j in 1..h {
                c.set_water(i, j, (level - (j - 1) as f32).clamp(0.0, 1.0));
            }
        }
        let mut s = Vec::new();
        c.slices(&mut s);
        assert_eq!(s.len(), w - 2, "по куску на столбец");
        let at = |i: usize| {
            s.iter()
                .find(|r| (r.x[0] - i as f32 * 0.1).abs() < 1e-4)
                .unwrap()
        };
        // Угол между столбцами 1 и 2 — середина их верхов (0,4 и 0,45).
        assert!((at(1).top[1] - 0.425).abs() < 1e-4, "{:?}", at(1));
        assert!((at(2).top[0] - 0.425).abs() < 1e-4, "{:?}", at(2));
        // У стенки угол — свой верх; ровная вода — ровный верх.
        assert!((at(1).top[0] - 0.4).abs() < 1e-4);
        assert_eq!(at(10).top, [0.5, 0.5]);
        assert!(at(10).open && (at(10).bottom - 0.1).abs() < 1e-6);
        // Всплеск: рябь бежит по клеткам и поднимает поверхность в `sample`.
        assert!(!c.rippling());
        let mut calm = c.clone();
        c.splash(1.05, -1.5);
        assert!(c.rippling());
        for _ in 0..20 {
            c.step(1.0 / 60.0);
            calm.step(1.0 / 60.0);
        }
        let (mut moved, mut still) = (Vec::new(), Vec::new());
        c.slices(&mut moved);
        calm.slices(&mut still);
        // Через треть секунды волна ушла от места всплеска (1,05) на ~0,3.
        let diff = |x: f32| {
            let pick = |v: &[Slice]| v.iter().find(|r| (r.x[0] - x).abs() < 1e-4).unwrap().top[0];
            (pick(&moved) - pick(&still)).abs()
        };
        assert!(diff(0.7) > 1e-3 && diff(1.4) > 1e-3, "рябь не пошла");
        let surface = |c: &Cells| c.sample([0.75, 0.15, 0.0]).unwrap().surface;
        assert!(
            (surface(&c) - surface(&calm)).abs() > 1e-4,
            "sample без ряби"
        );
        for _ in 0..60 * 10 {
            c.step(1.0 / 60.0);
        }
        assert!(!c.rippling(), "рябь не уснула");
    }
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    #[test]
    fn gate_pushes_water_up_and_pump_moves_it() {
        let mut c = Cells::new([0.0, 0.0], 0.1, 10, 10);
        for i in 0..10 {
            c.set_water(i, 0, 1.0);
        }
        let total = |c: &Cells| c.mass.iter().sum::<f32>();
        let before = total(&c);
        // Заслонка въехала в клетку с водой: вода не пропала, ушла выше.
        c.block(4, 0);
        assert!(c.is_solid(4, 0));
        assert!((total(&c) - before).abs() < 1e-6);
        assert!((c.water(4, 1) - 1.0).abs() < 1e-6);
        // Насос: забрал 0,02 м² (2 клетки) у одной точки — из неё и соседей.
        let got = c.take([0.15, 0.05], 0.02);
        assert!((got - 0.02).abs() < 1e-6, "{got}");
        assert!((total(&c) - (before - 2.0)).abs() < 1e-5);
        assert!((c.give([0.55, 0.85], got) - got).abs() < 1e-9);
        assert!((total(&c) - before).abs() < 1e-5);
        // В стену и за сетку — ничего.
        assert_eq!(c.give([0.45, 0.05], 0.01), 0.0);
        assert_eq!(c.take([5.0, 5.0], 0.01), 0.0);
    }
}
