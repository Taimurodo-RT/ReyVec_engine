//! Земля 2D (10.6): сетка вещества в разрезе, строка `j = 0` — нижняя.
//!
//! Край земли гладкий: в каждом углу клеток считается «доля земли» (сколько из четырёх
//! клеток вокруг угла твёрдые), и граница проводится по уровню 0,5 с интерполяцией
//! вдоль сторон клеток (marching squares). Поэтому склон из клеток-ступенек выходит
//! ровной наклонной линией, а одиночная клетка исчезает (её углы — по 0,25).
//!
//! Сетка делится на куски [`CHUNK`] × [`CHUNK`]. Для куска строится [`ChunkShape`]:
//! заливка (многоугольники) и кромка (ломаные). Правка клеток помечает куски
//! «грязными», перестраиваются только они (копание в 10.7).

use crate::noise::{value_noise_1d, value_noise_2d};
use serde::Deserialize;
use std::collections::HashMap;

/// Сторона куска, клеток.
pub const CHUNK: usize = 64;

/// Вещество клетки.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Matter {
    #[default]
    Empty = 0,
    Earth = 1,
    Stone = 2,
    Sand = 3,
}

impl Matter {
    pub fn solid(self) -> bool {
        self != Matter::Empty
    }
}

/// Земля 2D в файле сцены.
///
/// ```ron
/// // Рисунком: # земля, % камень, : песок, . пусто. Верхняя строка сверху.
/// Picture(at: (-4.0, -1.0), cell: 0.05, rows: ["....", "##..", "####"])
/// // Шумом: холмы и пещеры, одно и то же для одного seed.
/// Noise(at: (-4.0, -1.0), cell: 0.05, size: (160, 60), seed: 7)
/// ```
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub enum EarthDesc {
    Picture {
        at: (f32, f32),
        cell: f32,
        rows: Vec<String>,
    },
    Noise {
        at: (f32, f32),
        cell: f32,
        size: (usize, usize),
        seed: u32,
        #[serde(default = "default_ground")]
        ground: f32,
        #[serde(default = "default_hills")]
        hills: f32,
        #[serde(default = "default_hill_width")]
        hill_width: f32,
        #[serde(default = "default_caves")]
        caves: f32,
        #[serde(default = "default_stone")]
        stone_depth: usize,
        #[serde(default = "default_sand")]
        sand: usize,
    },
}

/// Земля шумом: поверхность холмами, под ней камень, в толще пещеры.
/// В файле сцены те же поля пишутся прямо в `Noise(...)`.
#[derive(Clone, Debug, PartialEq)]
pub struct NoiseDesc {
    pub seed: u32,
    /// Средняя высота поверхности, доля высоты сетки.
    pub ground: f32,
    /// Размах холмов, доля высоты сетки.
    pub hills: f32,
    /// Ширина холма, клеток.
    pub hill_width: f32,
    /// Сколько пещер: 0 — нет, 0,3 — много.
    pub caves: f32,
    /// Камень глубже стольких клеток под поверхностью.
    pub stone_depth: usize,
    /// Песок — столько клеток сверху на холмах.
    pub sand: usize,
}

fn default_ground() -> f32 {
    0.55
}
fn default_hills() -> f32 {
    0.2
}
fn default_hill_width() -> f32 {
    48.0
}
fn default_caves() -> f32 {
    0.12
}
fn default_stone() -> usize {
    14
}
fn default_sand() -> usize {
    2
}

/// Вид куска для рисования и столкновений, в метрах.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChunkShape {
    /// Заливка: выпуклые многоугольники (полосы целых клеток и срезанные клетки края).
    pub fill: Vec<(Matter, Vec<[f32; 2]>)>,
    /// Кромка: ломаные по краю земли, упрощённые (точки не дальше допуска от края).
    pub edges: Vec<Vec<[f32; 2]>>,
    /// Только для рисования: выпуклые многоугольники вещества поверх заливки на
    /// границе двух веществ (твёрдое их не берёт — под ними и так заливка).
    pub overlay: Vec<(Matter, Vec<[f32; 2]>)>,
}

#[derive(Clone, Debug)]
pub struct Earth2D {
    w: usize,
    h: usize,
    cell: f32,
    origin: [f32; 2],
    cells: Vec<Matter>,
    chunks: [usize; 2],
    dirty: Vec<bool>,
    /// Куски, где песок может сыпаться (там что-то менялось).
    sand_awake: Vec<bool>,
    /// Чередование направления обхода ряда: песок не сползает всегда влево.
    flip: bool,
}

impl Earth2D {
    /// Пустая сетка `w × h` клеток, левый нижний угол в `origin`.
    pub fn new(origin: [f32; 2], cell: f32, w: usize, h: usize) -> Self {
        let chunks = [w.div_ceil(CHUNK).max(1), h.div_ceil(CHUNK).max(1)];
        Earth2D {
            w,
            h,
            cell,
            origin,
            cells: vec![Matter::Empty; w * h],
            chunks,
            dirty: vec![true; chunks[0] * chunks[1]],
            sand_awake: vec![true; chunks[0] * chunks[1]],
            flip: false,
        }
    }

    pub fn from_desc(desc: &EarthDesc) -> Result<Self, String> {
        match desc {
            EarthDesc::Picture { at, cell, rows } => Self::from_picture(*at, *cell, rows),
            EarthDesc::Noise {
                at,
                cell,
                size,
                seed,
                ground,
                hills,
                hill_width,
                caves,
                stone_depth,
                sand,
            } => {
                let noise = &NoiseDesc {
                    seed: *seed,
                    ground: *ground,
                    hills: *hills,
                    hill_width: *hill_width,
                    caves: *caves,
                    stone_depth: *stone_depth,
                    sand: *sand,
                };
                if !cell.is_finite() || *cell <= 0.0 {
                    return Err(format!("земля: клетка {cell} — нужна больше нуля"));
                }
                if size.0 == 0 || size.1 == 0 || size.0 * size.1 > 16_000_000 {
                    return Err(format!(
                        "земля: размер {} × {} — от 1 до 16 млн клеток",
                        size.0, size.1
                    ));
                }
                Ok(Self::from_noise([at.0, at.1], *cell, size.0, size.1, noise))
            }
        }
    }

    /// Сетка рисунком: `#` земля, `%` камень, `:` песок, `.` или пробел — пусто.
    pub fn from_picture(at: (f32, f32), cell: f32, rows: &[String]) -> Result<Self, String> {
        if !cell.is_finite() || cell <= 0.0 {
            return Err(format!("земля: клетка {cell} — нужна больше нуля"));
        }
        let h = rows.len();
        let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
        if w == 0 {
            return Err("земля: пустой рисунок".into());
        }
        let mut e = Earth2D::new([at.0, at.1], cell, w, h);
        for (row, line) in rows.iter().enumerate() {
            let j = h - 1 - row;
            for (i, ch) in line.chars().enumerate() {
                let m = match ch {
                    '#' => Matter::Earth,
                    '%' => Matter::Stone,
                    ':' => Matter::Sand,
                    '.' | ' ' => Matter::Empty,
                    other => {
                        return Err(format!(
                            "земля: знак «{other}» в строке {} — бывают # % : .",
                            row + 1
                        ));
                    }
                };
                e.cells[j * w + i] = m;
            }
        }
        Ok(e)
    }

    /// Сетка шумом: одно и то же для одного `seed`.
    pub fn from_noise(origin: [f32; 2], cell: f32, w: usize, h: usize, n: &NoiseDesc) -> Self {
        let mut e = Earth2D::new(origin, cell, w, h);
        let hf = h as f32;
        for i in 0..w {
            let x = i as f32 / n.hill_width.max(1.0);
            let wave =
                value_noise_1d(n.seed, x) * 0.7 + value_noise_1d(n.seed ^ 0x9e37, x * 2.7) * 0.3;
            let top = ((n.ground + n.hills * (wave * 2.0 - 1.0)) * hf).clamp(0.0, hf) as usize;
            for j in 0..top.min(h) {
                let depth = top - j;
                let cave = value_noise_2d(n.seed ^ 0x51ed, i as f32 / 14.0, j as f32 / 9.0);
                let m = if depth > 3 && cave < n.caves {
                    Matter::Empty
                } else if depth > n.stone_depth {
                    Matter::Stone
                } else if depth <= n.sand && wave > 0.6 {
                    Matter::Sand
                } else {
                    Matter::Earth
                };
                e.cells[j * w + i] = m;
            }
        }
        e
    }

    pub fn size(&self) -> [usize; 2] {
        [self.w, self.h]
    }

    pub fn cell(&self) -> f32 {
        self.cell
    }

    pub fn origin(&self) -> [f32; 2] {
        self.origin
    }

    pub fn chunks(&self) -> [usize; 2] {
        self.chunks
    }

    pub fn get(&self, i: usize, j: usize) -> Matter {
        self.cells[j * self.w + i]
    }

    pub fn solid(&self, i: usize, j: usize) -> bool {
        self.get(i, j).solid()
    }

    /// Поставить вещество в клетку; кусок клетки и соседние (их край зависит от углов
    /// на границе) становятся «грязными».
    pub fn set(&mut self, i: usize, j: usize, m: Matter) {
        let k = j * self.w + i;
        if self.cells[k] == m {
            return;
        }
        self.cells[k] = m;
        // Клетка входит в углы квадратов края от (i − 1, j − 1) до (i + 1, j + 1): их куски.
        let (a0, a1) = (
            i.saturating_sub(1) / CHUNK,
            ((i + 1) / CHUNK).min(self.chunks[0] - 1),
        );
        let (b0, b1) = (
            j.saturating_sub(1) / CHUNK,
            ((j + 1) / CHUNK).min(self.chunks[1] - 1),
        );
        for b in b0..=b1 {
            for a in a0..=a1 {
                self.dirty[b * self.chunks[0] + a] = true;
                self.sand_awake[b * self.chunks[0] + a] = true;
            }
        }
        // Выкопали из-под песка: песок куска выше тоже может посыпаться.
        if m == Matter::Empty && (j + 1).is_multiple_of(CHUNK) && j / CHUNK + 1 < self.chunks[1] {
            self.sand_awake[(j / CHUNK + 1) * self.chunks[0] + i / CHUNK] = true;
        }
    }

    /// Клетка под точкой (метры), если она в сетке.
    pub fn cell_at(&self, at: [f32; 2]) -> Option<(usize, usize)> {
        let fx = (at[0] - self.origin[0]) / self.cell;
        let fy = (at[1] - self.origin[1]) / self.cell;
        if !(fx >= 0.0 && fy >= 0.0) {
            return None;
        }
        let (i, j) = (fx as usize, fy as usize);
        (i < self.w && j < self.h).then_some((i, j))
    }

    /// Поставить вещество в круг (метры): `Empty` — выкопать. Сколько клеток поменялось.
    pub fn paint_circle(&mut self, center: [f32; 2], r: f32, m: Matter) -> usize {
        let to_cell = |v: f32, o: f32| ((v - o) / self.cell).floor();
        let i0 = to_cell(center[0] - r, self.origin[0]).max(0.0) as usize;
        let j0 = to_cell(center[1] - r, self.origin[1]).max(0.0) as usize;
        let i1 = (to_cell(center[0] + r, self.origin[0]) + 1.0).clamp(0.0, self.w as f32) as usize;
        let j1 = (to_cell(center[1] + r, self.origin[1]) + 1.0).clamp(0.0, self.h as f32) as usize;
        let mut changed = 0;
        for j in j0..j1 {
            for i in i0..i1 {
                let x = self.origin[0] + (i as f32 + 0.5) * self.cell - center[0];
                let y = self.origin[1] + (j as f32 + 0.5) * self.cell - center[1];
                if x * x + y * y <= r * r && self.get(i, j) != m {
                    self.set(i, j, m);
                    changed += 1;
                }
            }
        }
        changed
    }

    /// Номера грязных кусков (и сбросить отметку).
    /// Прямоугольник куска `c` в метрах: `[x0, y0, x1, y1]`.
    pub fn chunk_rect(&self, c: usize) -> [f32; 4] {
        let (ci, cj) = (c % self.chunks[0], c / self.chunks[0]);
        let (i0, j0) = (ci * CHUNK, cj * CHUNK);
        let (i1, j1) = ((i0 + CHUNK).min(self.w), (j0 + CHUNK).min(self.h));
        let o = self.origin;
        [
            o[0] + i0 as f32 * self.cell,
            o[1] + j0 as f32 * self.cell,
            o[0] + i1 as f32 * self.cell,
            o[1] + j1 as f32 * self.cell,
        ]
    }

    /// Шаг песка: песчинка падает вниз, если под ней пусто, иначе скатывается вниз-вбок,
    /// если там и сбоку пусто (откос 45°). Только в кусках, где что-то менялось; кусок,
    /// где ничего не сдвинулось, засыпает. Сколько песчинок сдвинулось.
    pub fn step_sand(&mut self) -> usize {
        let cx = self.chunks[0];
        let awake: Vec<usize> = (0..self.sand_awake.len())
            .filter(|&c| self.sand_awake[c])
            .collect();
        self.flip = !self.flip;
        let mut moved = 0;
        // Куски снизу вверх, ряды снизу вверх: упавшая песчинка за шаг падает на клетку.
        for c in awake {
            self.sand_awake[c] = false;
            let (i0, j0) = ((c % cx) * CHUNK, (c / cx) * CHUNK);
            let (i1, j1) = ((i0 + CHUNK).min(self.w), (j0 + CHUNK).min(self.h));
            let mut here = 0;
            for j in j0.max(1)..j1 {
                for n in 0..i1 - i0 {
                    let i = if self.flip { i1 - 1 - n } else { i0 + n };
                    if self.get(i, j) != Matter::Sand {
                        continue;
                    }
                    let to = if self.get(i, j - 1) == Matter::Empty {
                        Some(i)
                    } else {
                        let sides = if self.flip { [1isize, -1] } else { [-1, 1] };
                        sides.into_iter().find_map(|d| {
                            let x = i.checked_add_signed(d).filter(|&x| x < self.w)?;
                            (self.get(x, j) == Matter::Empty && self.get(x, j - 1) == Matter::Empty)
                                .then_some(x)
                        })
                    };
                    if let Some(x) = to {
                        self.set(i, j, Matter::Empty);
                        self.set(x, j - 1, Matter::Sand);
                        here += 1;
                    }
                }
            }
            moved += here;
            if here == 0 {
                // `set` выше мог разбудить этот кусок заново, но здесь всё лежит.
                self.sand_awake[c] = false;
            }
        }
        moved
    }

    /// Сетка в байтах для файла сохранения (10.11): `RVE1`, ширина и высота (u32), потом
    /// пары «сколько клеток подряд (u32), вещество (байт)».
    pub fn save(&self) -> Vec<u8> {
        let mut out = b"RVE1".to_vec();
        out.extend_from_slice(&(self.w as u32).to_le_bytes());
        out.extend_from_slice(&(self.h as u32).to_le_bytes());
        let mut k = 0;
        while k < self.cells.len() {
            let m = self.cells[k];
            let start = k;
            while k < self.cells.len() && self.cells[k] == m {
                k += 1;
            }
            out.extend_from_slice(&((k - start) as u32).to_le_bytes());
            out.push(m as u8);
        }
        out
    }

    /// Сетка из [`Self::save`]: только для земли того же размера. Изменённые клетки
    /// помечают свои куски, как при копании. Ошибка — сетка не тронута.
    pub fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
        let u32_at = |at: usize| -> Option<usize> {
            Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
        };
        if bytes.get(..4) != Some(b"RVE1".as_slice()) {
            return Err("земля: не те байты сохранения".into());
        }
        let (w, h) = (u32_at(4).unwrap_or(0), u32_at(8).unwrap_or(0));
        if [w, h] != [self.w, self.h] {
            return Err(format!(
                "земля в сохранении {w} × {h}, а в сцене {} × {}",
                self.w, self.h
            ));
        }
        let mut cells = Vec::with_capacity(self.cells.len());
        let mut at = 12;
        while at < bytes.len() {
            let n = u32_at(at).ok_or("земля: байты оборваны")?;
            let m = match bytes.get(at + 4) {
                Some(0) => Matter::Empty,
                Some(1) => Matter::Earth,
                Some(2) => Matter::Stone,
                Some(3) => Matter::Sand,
                _ => return Err("земля: неизвестное вещество".into()),
            };
            if cells.len() + n > self.cells.len() {
                return Err("земля: клеток больше, чем в сетке".into());
            }
            cells.extend(std::iter::repeat_n(m, n));
            at += 5;
        }
        if cells.len() != self.cells.len() {
            return Err("земля: клеток меньше, чем в сетке".into());
        }
        for (k, m) in cells.into_iter().enumerate() {
            self.set(k % self.w, k / self.w, m);
        }
        Ok(())
    }

    pub fn take_dirty(&mut self) -> Vec<usize> {
        let out: Vec<usize> = (0..self.dirty.len()).filter(|&c| self.dirty[c]).collect();
        self.dirty.fill(false);
        out
    }

    /// Доля земли в углу клеток `(ci, cj)` (0..=w, 0..=h): сколько из четырёх клеток
    /// вокруг твёрдые. За краем сетки — как у ближней клетки.
    fn corner(&self, ci: usize, cj: usize) -> f32 {
        let mut n = 0;
        for (di, dj) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let i = (ci + di).saturating_sub(1).min(self.w - 1);
            let j = (cj + dj).saturating_sub(1).min(self.h - 1);
            if self.solid(i, j) {
                n += 1;
            }
        }
        n as f32 * 0.25
    }

    /// Доля вещества `m` в углу клеток `(ci, cj)`: сколько из четырёх клеток вокруг из
    /// него. За краем сетки — как у ближней клетки.
    fn matter_corner(&self, m: Matter, ci: usize, cj: usize) -> f32 {
        let mut n = 0;
        for (di, dj) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let i = (ci + di).saturating_sub(1).min(self.w - 1);
            let j = (cj + dj).saturating_sub(1).min(self.h - 1);
            if self.get(i, j) == m {
                n += 1;
            }
        }
        n as f32 * 0.25
    }

    /// Твёрдые вещества среди клеток i − 1 … i + 1, j − 1 … j + 1 (их читают углы клетки)
    /// по порядку рисования: камень внизу, на нём земля, сверху песок.
    fn matters_around(&self, i: usize, j: usize) -> Vec<Matter> {
        let mut seen = [false; 4];
        for dj in 0..3 {
            for di in 0..3 {
                let x = (i + di).saturating_sub(1).min(self.w - 1);
                let y = (j + dj).saturating_sub(1).min(self.h - 1);
                seen[self.get(x, y) as usize] = true;
            }
        }
        [Matter::Stone, Matter::Earth, Matter::Sand]
            .into_iter()
            .filter(|&m| seen[m as usize])
            .collect()
    }

    /// Вещество для заливки клетки: своё, если клетка твёрдая, иначе первого твёрдого
    /// соседа (срезанный край пустой клетки рядом с камнем — камень).
    fn matter_near(&self, i: usize, j: usize) -> Matter {
        let (i, j) = (i.min(self.w - 1), j.min(self.h - 1));
        let here = self.get(i, j);
        if here.solid() {
            return here;
        }
        let near = [
            (i.wrapping_sub(1), j),
            (i + 1, j),
            (i, j.wrapping_sub(1)),
            (i, j + 1),
        ];
        near.into_iter()
            .filter(|&(x, y)| x < self.w && y < self.h)
            .map(|(x, y)| self.get(x, y))
            .find(|m| m.solid())
            .unwrap_or(Matter::Earth)
    }

    /// Вид куска `c` (номер `cj * chunks_x + ci`).
    pub fn chunk_shape(&self, c: usize) -> ChunkShape {
        let (ci, cj) = (c % self.chunks[0], c / self.chunks[0]);
        let (i0, j0) = (ci * CHUNK, cj * CHUNK);
        let (i1, j1) = ((i0 + CHUNK).min(self.w), (j0 + CHUNK).min(self.h));
        let cs = self.cell;
        let pos = |i: f32, j: f32| [self.origin[0] + i * cs, self.origin[1] + j * cs];
        let mut shape = ChunkShape::default();
        let mut segments: Vec<([f32; 2], [f32; 2])> = Vec::new();
        // Полосы прошлого ряда: (начало, конец, вещество) → номер в заливке. Полоса той
        // же ширины и вещества рядом выше продолжает прямоугольник вверх.
        let mut below: HashMap<(usize, usize, Matter), usize> = HashMap::new();
        for j in j0..j1 {
            let mut here = HashMap::new();
            // Целые клетки подряд одного вещества — одна полоса.
            let mut run: Option<(usize, Matter)> = None;
            for i in i0..=i1 {
                let solid = i < i1
                    && self.corner(i, j) >= 0.5
                    && self.corner(i + 1, j) >= 0.5
                    && self.corner(i + 1, j + 1) >= 0.5
                    && self.corner(i, j + 1) >= 0.5;
                // Углы клетки читают клетки i − 1 … i + 1: разные вещества среди них —
                // граница веществ, она строится так же гладко, как край (ниже).
                let mixed = if solid {
                    self.matters_around(i, j)
                } else {
                    Vec::new()
                };
                let full = solid;
                let matter = match mixed.first() {
                    Some(&m) if mixed.len() > 1 => m,
                    _ if full => self.matter_near(i, j),
                    _ => Matter::Empty,
                };
                if mixed.len() > 1 {
                    // Граница веществ: клетка — полосой нижнего вещества, а следующие
                    // ложатся поверх срезом по своей доле в углах (порог 0,5), так же
                    // гладко, как край земли.
                    let p = [
                        [i as f32, j as f32],
                        [i as f32 + 1.0, j as f32],
                        [i as f32 + 1.0, j as f32 + 1.0],
                        [i as f32, j as f32 + 1.0],
                    ];
                    for &m in &mixed[1..] {
                        let v = [
                            self.matter_corner(m, i, j),
                            self.matter_corner(m, i + 1, j),
                            self.matter_corner(m, i + 1, j + 1),
                            self.matter_corner(m, i, j + 1),
                        ];
                        let mut poly = Vec::with_capacity(6);
                        for k in 0..4 {
                            let n = (k + 1) % 4;
                            if v[k] >= 0.5 {
                                poly.push(pos(p[k][0], p[k][1]));
                            }
                            if (v[k] >= 0.5) != (v[n] >= 0.5) {
                                let t = ((0.5 - v[k]) / (v[n] - v[k])).clamp(0.0, 1.0);
                                poly.push(pos(
                                    p[k][0] + (p[n][0] - p[k][0]) * t,
                                    p[k][1] + (p[n][1] - p[k][1]) * t,
                                ));
                            }
                        }
                        poly.dedup_by(|a, b| close(*a, *b, cs));
                        if poly.len() > 1 && close(poly[0], poly[poly.len() - 1], cs) {
                            poly.pop();
                        }
                        if poly.len() >= 3 {
                            shape.overlay.push((m, poly));
                        }
                    }
                }
                if let Some((s, m)) = run
                    && (!full || m != matter)
                {
                    let y1 = pos(0.0, j as f32 + 1.0)[1];
                    if let Some(&k) = below.get(&(s, i, m)) {
                        let r = &mut shape.fill[k].1;
                        r[2][1] = y1;
                        r[3][1] = y1;
                        here.insert((s, i, m), k);
                    } else {
                        let (a, b) = (s as f32, i as f32);
                        let y0 = j as f32;
                        here.insert((s, i, m), shape.fill.len());
                        shape.fill.push((
                            m,
                            vec![pos(a, y0), pos(b, y0), pos(b, y0 + 1.0), pos(a, y0 + 1.0)],
                        ));
                    }
                    run = None;
                }
                if full {
                    if run.is_none() {
                        run = Some((i, matter));
                    }
                    continue;
                }
                if i == i1 {
                    continue;
                }
                let matter = self.matter_near(i, j);
                // Клетка края: срезанный многоугольник и отрезки кромки.
                let v = [
                    self.corner(i, j),
                    self.corner(i + 1, j),
                    self.corner(i + 1, j + 1),
                    self.corner(i, j + 1),
                ];
                let p = [
                    [i as f32, j as f32],
                    [i as f32 + 1.0, j as f32],
                    [i as f32 + 1.0, j as f32 + 1.0],
                    [i as f32, j as f32 + 1.0],
                ];
                let inside = v.map(|x| x >= 0.5);
                if !inside.iter().any(|&b| b) {
                    continue;
                }
                let cross = |a: usize, b: usize| {
                    let t = ((0.5 - v[a]) / (v[b] - v[a])).clamp(0.0, 1.0);
                    [
                        p[a][0] + (p[b][0] - p[a][0]) * t,
                        p[a][1] + (p[b][1] - p[a][1]) * t,
                    ]
                };
                // Седло (земля в двух противоположных углах): если сама клетка пуста —
                // два отдельных куска, иначе один.
                let saddle =
                    inside[0] == inside[2] && inside[1] == inside[3] && inside[0] != inside[1];
                if saddle && !self.solid(i, j) {
                    for k in [0, 1, 2, 3].into_iter().filter(|&k| inside[k]) {
                        let (prev, next) = ((k + 3) % 4, (k + 1) % 4);
                        let a = cross(prev, k);
                        let b = cross(k, next);
                        shape.fill.push((
                            matter,
                            vec![pos(a[0], a[1]), pos(p[k][0], p[k][1]), pos(b[0], b[1])],
                        ));
                        segments.push((pos(b[0], b[1]), pos(a[0], a[1])));
                    }
                    continue;
                }
                let mut poly = Vec::with_capacity(6);
                let mut cuts = Vec::with_capacity(4);
                for k in 0..4 {
                    let n = (k + 1) % 4;
                    if inside[k] {
                        poly.push(pos(p[k][0], p[k][1]));
                    }
                    if inside[k] != inside[n] {
                        let q = cross(k, n);
                        poly.push(pos(q[0], q[1]));
                        cuts.push((pos(q[0], q[1]), inside[k]));
                    }
                }
                poly.dedup_by(|a, b| close(*a, *b, cs));
                if poly.len() > 1 && close(poly[0], poly[poly.len() - 1], cs) {
                    poly.pop();
                }
                if poly.len() >= 3 {
                    shape.fill.push((matter, poly));
                }
                // Кромка: из точки, где земля кончается, в точку, где начинается (земля
                // слева по ходу — так у всех отрезков одно направление).
                if cuts.len() == 2 {
                    let (a, b) = if cuts[0].1 {
                        (cuts[0].0, cuts[1].0)
                    } else {
                        (cuts[1].0, cuts[0].0)
                    };
                    segments.push((a, b));
                } else if cuts.len() == 4 {
                    // Седло в твёрдой клетке: две кромки.
                    for pair in [(0, 1), (2, 3)] {
                        let (x, y) = (cuts[pair.0], cuts[pair.1]);
                        let (a, b) = if x.1 { (x.0, y.0) } else { (y.0, x.0) };
                        segments.push((a, b));
                    }
                }
            }
            below = here;
        }
        // Срез точно по углу клетки даёт отрезок нулевой длины.
        segments.retain(|(a, b)| !close(*a, *b, cs));
        shape.edges = chain(&segments, cs)
            .into_iter()
            .map(|line| simplify(&line, cs * 0.2))
            .collect();
        shape
    }
}

/// Точки совпадают (с допуском в тысячную клетки).
fn close(a: [f32; 2], b: [f32; 2], cell: f32) -> bool {
    (a[0] - b[0]).abs() < cell * 1e-3 && (a[1] - b[1]).abs() < cell * 1e-3
}

/// Отрезки — в ломаные: конец одного совпадает с началом следующего.
fn chain(segments: &[([f32; 2], [f32; 2])], cell: f32) -> Vec<Vec<[f32; 2]>> {
    let key = |p: [f32; 2]| {
        (
            (p[0] / cell * 1024.0).round() as i64,
            (p[1] / cell * 1024.0).round() as i64,
        )
    };
    let mut from: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut to_count: HashMap<(i64, i64), usize> = HashMap::new();
    for (k, s) in segments.iter().enumerate() {
        from.entry(key(s.0)).or_default().push(k);
        *to_count.entry(key(s.1)).or_default() += 1;
    }
    let mut used = vec![false; segments.len()];
    let mut lines = Vec::new();
    // Сначала открытые (начало, в которое ничего не входит), потом замкнутые.
    let starts: Vec<usize> = (0..segments.len())
        .filter(|&k| !to_count.contains_key(&key(segments[k].0)))
        .chain(0..segments.len())
        .collect();
    for start in starts {
        if used[start] {
            continue;
        }
        let mut line = vec![segments[start].0, segments[start].1];
        used[start] = true;
        let mut at = segments[start].1;
        while let Some(next) = from
            .get(&key(at))
            .and_then(|list| list.iter().copied().find(|&k| !used[k]))
        {
            used[next] = true;
            at = segments[next].1;
            line.push(at);
        }
        lines.push(line);
    }
    lines
}

/// Упрощение ломаной (Douglas–Peucker): выкинуть точки ближе `tol` к прямой.
fn simplify(line: &[[f32; 2]], tol: f32) -> Vec<[f32; 2]> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut stack = vec![(0, line.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (line[a], line[b]);
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let len = (dx * dx + dy * dy).sqrt();
        let mut far = (0.0, a);
        for (k, p) in line.iter().enumerate().take(b).skip(a + 1) {
            let d = if len < 1e-9 {
                ((p[0] - pa[0]).powi(2) + (p[1] - pa[1]).powi(2)).sqrt()
            } else {
                ((p[0] - pa[0]) * dy - (p[1] - pa[1]) * dx).abs() / len
            };
            if d > far.0 {
                far = (d, k);
            }
        }
        if far.0 > tol {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    line.iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(poly: &[[f32; 2]]) -> f32 {
        let mut s = 0.0;
        for k in 0..poly.len() {
            let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
            s += a[0] * b[1] - b[0] * a[1];
        }
        s * 0.5
    }

    fn rows(r: &[&str]) -> Vec<String> {
        r.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn flat_ground_fills_and_has_one_straight_edge() {
        // 20 клеток в ширину, 4 ряда земли из 8.
        let mut lines = vec!["....................".to_string(); 4];
        lines.extend(vec!["####################".to_string(); 4]);
        let e = Earth2D::from_picture((0.0, 0.0), 0.1, &lines).expect("рисунок");
        let s = e.chunk_shape(0);
        let filled: f32 = s.fill.iter().map(|(_, p)| area(p)).sum();
        // Край — по середине между рядом земли и рядом пустоты: ровно 4 ряда.
        assert!((filled - 2.0 * 0.4).abs() < 1e-4, "{filled}");
        assert!(
            s.fill.iter().all(|(_, p)| area(p) > 0.0),
            "многоугольники против часовой"
        );
        assert_eq!(s.edges.len(), 1, "{:?}", s.edges);
        let edge = &s.edges[0];
        assert_eq!(edge.len(), 2, "прямая кромка — две точки: {edge:?}");
        assert!(edge.iter().all(|p| (p[1] - 0.4).abs() < 1e-5));
        // Земля слева по ходу кромки: кромка идёт справа налево.
        assert!(edge[0][0] > edge[1][0]);
    }

    #[test]
    fn matter_border_is_cut_like_the_edge() {
        // Земля над камнем ступеньками в клетку: граница веществ — срезы поверх заливки,
        // а не лесенка; твёрдое (заливка) — без дыр.
        let lines: Vec<String> = [
            "##########",
            "##########",
            "######%%%%",
            "###%%%%%%%",
            "%%%%%%%%%%",
        ]
        .map(String::from)
        .to_vec();
        let e = Earth2D::from_picture((0.0, 0.0), 1.0, &lines).expect("рисунок");
        let s = e.chunk_shape(0);
        let total: f32 = s.fill.iter().map(|(_, p)| area(p)).sum();
        assert!((total - 50.0).abs() < 1e-4, "{total}");
        assert!(!s.overlay.is_empty());
        assert!(s.overlay.iter().all(|(m, _)| *m == Matter::Earth));
        let slanted = s.overlay.iter().any(|(_, p)| {
            (0..p.len()).any(|k| {
                let (a, b) = (p[k], p[(k + 1) % p.len()]);
                (a[0] - b[0]).abs() > 1e-4 && (a[1] - b[1]).abs() > 1e-4
            })
        });
        assert!(slanted, "граница земли и камня косая: {:?}", s.overlay);
    }

    #[test]
    fn full_rows_merge_into_rectangles_by_matter() {
        // Две строки пусто, сверху три ряда земли, под ними три ряда камня.
        let mut lines = vec!["..........".to_string(); 2];
        lines.extend(vec!["##########".to_string(); 3]);
        lines.extend(vec!["%%%%%%%%%%".to_string(); 3]);
        let e = Earth2D::from_picture((0.0, 0.0), 1.0, &lines).expect("рисунок");
        let s = e.chunk_shape(0);
        let of = |m: Matter| s.fill.iter().filter(|(k, _)| *k == m).count();
        assert_eq!(of(Matter::Stone), 1, "{:?}", s.fill);
        assert_eq!(of(Matter::Earth), 1, "{:?}", s.fill);
        let total: f32 = s.fill.iter().map(|(_, p)| area(p)).sum();
        assert!((total - 60.0).abs() < 1e-4, "{total}");
    }

    #[test]
    fn steps_become_a_smooth_slope() {
        let e = Earth2D::from_picture(
            (0.0, 0.0),
            1.0,
            &rows(&["........", "......##", "....####", "..######", "########"]),
        )
        .expect("рисунок");
        let s = e.chunk_shape(0);
        // Лесенка по 2 клетки — наклон 1:2, одна ломаная почти прямая.
        assert_eq!(s.edges.len(), 1);
        assert!(s.edges[0].len() <= 4, "{:?}", s.edges[0]);
    }

    #[test]
    fn lone_cells_vanish_and_holes_get_closed_edges() {
        let e = Earth2D::from_picture((0.0, 0.0), 1.0, &rows(&["......", "..#...", "......"]))
            .expect("рисунок");
        let s = e.chunk_shape(0);
        assert!(
            s.fill.is_empty() && s.edges.is_empty(),
            "одиночная клетка: {s:?}"
        );
        // Пещера внутри земли: замкнутая кромка.
        let e = Earth2D::from_picture(
            (0.0, 0.0),
            1.0,
            &rows(&[
                "########", "########", "##....##", "##....##", "########", "########",
            ]),
        )
        .expect("рисунок");
        let s = e.chunk_shape(0);
        assert_eq!(s.edges.len(), 1, "{:?}", s.edges);
        let edge = &s.edges[0];
        assert_eq!(edge.first(), edge.last(), "замкнута: {edge:?}");
    }

    #[test]
    fn digging_marks_only_nearby_chunks() {
        let mut e = Earth2D::from_noise(
            [0.0, 0.0],
            0.05,
            300,
            200,
            &NoiseDesc {
                seed: 7,
                ground: 0.6,
                hills: 0.15,
                hill_width: 48.0,
                caves: 0.12,
                stone_depth: 14,
                sand: 2,
            },
        );
        assert_eq!(e.chunks(), [5, 4]);
        assert_eq!(e.take_dirty().len(), 20, "сначала строится всё");
        assert!(e.take_dirty().is_empty());
        let dug = e.paint_circle([1.0, 2.0], 0.3, Matter::Empty);
        assert!(dug > 50, "{dug}");
        let dirty = e.take_dirty();
        assert_eq!(dirty, vec![0], "яма внутри первого куска");
        // Клетка у края куска задевает и соседа: его край читает её угол.
        e.set(64, 40, Matter::Empty);
        assert_eq!(e.take_dirty(), vec![0, 1]);
        assert!(e.cell_at([1.0, 2.0]).is_some_and(|(i, j)| !e.solid(i, j)));
        // Тот же seed — та же земля.
        let again = Earth2D::from_noise(
            [0.0, 0.0],
            0.05,
            300,
            200,
            &NoiseDesc {
                seed: 7,
                ground: 0.6,
                hills: 0.15,
                hill_width: 48.0,
                caves: 0.12,
                stone_depth: 14,
                sand: 2,
            },
        );
        assert_eq!(again.get(250, 50), e.get(250, 50));
        let kinds: std::collections::HashSet<Matter> = again.cells.iter().copied().collect();
        assert!(
            kinds.contains(&Matter::Stone)
                && kinds.contains(&Matter::Earth)
                && kinds.contains(&Matter::Empty)
        );
    }

    #[test]
    fn sand_falls_into_a_pit_and_piles_up() {
        let mut e = Earth2D::from_picture(
            (0.0, 0.0),
            1.0,
            &rows(&[
                "....::....",
                "....::....",
                "##########",
                "##########",
                "##########",
            ]),
        )
        .expect("рисунок");
        let sand = |e: &Earth2D| e.cells.iter().filter(|m| **m == Matter::Sand).count();
        // Под песком нет опоры только после копания: сначала песок лежит.
        while e.step_sand() > 0 {}
        assert_eq!(e.get(4, 3), Matter::Sand);
        // Яма шириной 4 и глубиной 3 под песком.
        for i in 3..7 {
            for j in 0..3 {
                e.set(i, j, Matter::Empty);
            }
        }
        e.take_dirty();
        let mut steps = 0;
        while e.step_sand() > 0 {
            steps += 1;
            assert!(steps < 50, "песок не успокоился");
        }
        assert_eq!(sand(&e), 4, "песок не пропадает");
        // Всё упало на дно ямы.
        assert!((3..7).all(|i| e.get(i, 4) == Matter::Empty && e.get(i, 3) == Matter::Empty));
        let bottom = (3..7).filter(|&i| e.get(i, 0) == Matter::Sand).count();
        assert!(bottom >= 3, "на дне {bottom}");
        assert!(!e.take_dirty().is_empty(), "куски помечены для перестройки");
    }

    #[test]
    fn scene_file_descriptions_parse() {
        let d: Vec<EarthDesc> = ron::from_str(
            r##"[
                Picture(at: (0.0, 0.0), cell: 0.05, rows: ["..", "#%"]),
                Noise(at: (-1.0, 0.0), cell: 0.05, size: (64, 32), seed: 3, caves: 0.0),
            ]"##,
        )
        .expect("RON");
        let a = Earth2D::from_desc(&d[0]).expect("рисунок");
        assert_eq!(a.get(1, 0), Matter::Stone);
        let b = Earth2D::from_desc(&d[1]).expect("шум");
        assert_eq!(b.size(), [64, 32]);
        let bad = Earth2D::from_picture((0.0, 0.0), 1.0, &rows(&["#x"])).expect_err("знак");
        assert!(bad.contains("«x»"), "{bad}");
    }

    #[test]
    fn save_and_load_bring_dug_earth_back() {
        let n = NoiseDesc {
            seed: 3,
            ground: 0.6,
            hills: 0.15,
            hill_width: 48.0,
            caves: 0.12,
            stone_depth: 14,
            sand: 2,
        };
        let mut e = Earth2D::from_noise([0.0, 0.0], 0.05, 150, 80, &n);
        let fresh = e.clone();
        e.paint_circle([3.0, 1.5], 0.6, Matter::Empty);
        e.paint_circle([5.0, 0.5], 0.3, Matter::Sand);
        let bytes = e.save();
        assert!(bytes.len() < 150 * 80 / 4, "сжатие: {} байт", bytes.len());
        let mut back = fresh.clone();
        back.take_dirty();
        back.load(&bytes).expect("та же сетка");
        assert_eq!(back.cells, e.cells);
        assert!(!back.take_dirty().is_empty(), "куски помечены");
        // Другой размер и мусор — ошибка, сетка не тронута.
        let mut small = Earth2D::new([0.0, 0.0], 0.05, 10, 10);
        assert!(small.load(&bytes).unwrap_err().contains("150 × 80"));
        assert!(back.load(b"RVE1xx").is_err());
        assert_eq!(back.cells, e.cells);
    }
}
