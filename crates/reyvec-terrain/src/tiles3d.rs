//! Плитки 3D (10.24): уровень из готовых кусков на сетке — пол, стена, угол. Человек
//! рисует в файле сцены, какие **узлы** сетки заняты комнатой (строки символов, по
//! этажам), а вид каждой плитки движок выбирает сам по четырём узлам вокруг неё:
//! «двойная сетка», как в Townscaper и Bad North (доклады Оскара Стольберга). Плитка
//! лежит между четырьмя узлами; заняты все четыре — пол, ни одного — пусто, часть —
//! стена по границе занятого: прямая, внешний угол, внутренний угол или «крест» (два
//! узла наискось). Так шестью видами плиток в четырёх поворотах закрываются любые
//! очертания, и стены сами замыкаются в углах.
//!
//! Здесь — данные и выбор вида; формы плиток собирает сцена (`reyvec-sdf`).

use serde::Deserialize;

/// Больше узлов по стороне этажа не бывает.
pub const MAX_NODES: usize = 256;
/// Больше этажей не бывает.
pub const MAX_STOREYS: usize = 16;

/// Плитки в файле сцены (`tiles3d: (...)`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tiles3Desc {
    /// Где узел (0, 0) нижнего этажа: (x, y, z), y — верх пола.
    #[serde(default)]
    pub at: [f32; 3],
    /// Шаг сетки, м (между узлами).
    #[serde(default = "cell")]
    pub cell: f32,
    /// Высота этажа, м (от пола до пола следующего).
    #[serde(default = "storey")]
    pub storey: f32,
    /// Стены: материал и толщина.
    pub wall: Tiles3Part,
    /// Пол: материал и толщина.
    pub floor: Tiles3Part,
    /// Крыша над занятыми узлами, над которыми этаж выше пуст.
    #[serde(default)]
    pub roof: bool,
    /// Этажи снизу вверх: строки узлов. Строка идёт вдоль x, следующая строка — на шаг
    /// дальше по z. Пробел или `-` — пусто, любой другой символ (обычно `.` или `#`) —
    /// узел занят комнатой.
    pub floors: Vec<Vec<String>>,
}

fn cell() -> f32 {
    2.0
}

fn storey() -> f32 {
    3.0
}

/// Материал и толщина части плитки.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tiles3Part {
    pub material: String,
    #[serde(default = "thick")]
    pub thick: f32,
}

fn thick() -> f32 {
    0.25
}

/// Вид плитки по её четырём узлам (без поворота).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TileKind {
    /// Ни одного занятого узла.
    Empty,
    /// Один: внешний угол стены, четверть пола.
    Outer,
    /// Два рядом: прямая стена, половина пола.
    Straight,
    /// Два наискось: «крест» — две четверти пола, стены от середины к четырём краям.
    Diagonal,
    /// Три: внутренний угол стены, три четверти пола.
    Inner,
    /// Все четыре: пол без стен.
    Full,
}

/// Узлы плитки по кругу: (0, 0), (1, 0), (1, 1), (0, 1) — против часовой при взгляде
/// сверху на оси x вправо, z вниз. Бит `k` маски — узел `k`.
pub const CORNERS: [[usize; 2]; 4] = [[0, 0], [1, 0], [1, 1], [0, 1]];

/// Вид и поворот по маске узлов: поворот `r` — маска вида, сдвинутая по кругу на `r`
/// узлов (вид `Outer` с поворотом 0 — занят узел 0).
pub fn kind_of(mask: u8) -> (TileKind, u8) {
    let mask = mask & 0xF;
    let base = |m: u8| -> TileKind {
        match m.count_ones() {
            0 => TileKind::Empty,
            1 => TileKind::Outer,
            2 if m == 0b0101 || m == 0b1010 => TileKind::Diagonal,
            2 => TileKind::Straight,
            3 => TileKind::Inner,
            _ => TileKind::Full,
        }
    };
    let kind = base(mask);
    // Образцы вида при повороте 0.
    let canon = match kind {
        TileKind::Empty => 0b0000,
        TileKind::Outer => 0b0001,
        TileKind::Straight => 0b0011,
        TileKind::Diagonal => 0b0101,
        TileKind::Inner => 0b0111,
        TileKind::Full => 0b1111,
    };
    for r in 0..4u8 {
        if rotate(canon, r) == mask {
            return (kind, r);
        }
    }
    (kind, 0)
}

/// Маска, сдвинутая по кругу узлов на `r`.
pub fn rotate(mask: u8, r: u8) -> u8 {
    let r = r % 4;
    ((mask << r) | (mask >> (4 - r))) & 0xF
}

/// Плитка уровня: где (номер по x и z, этаж), маска узлов и вид.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    /// Плитка (i, j) лежит между узлами i…i+1 и j…j+1; бывает −1 (у края).
    pub i: i32,
    pub j: i32,
    pub storey: usize,
    pub mask: u8,
    pub kind: TileKind,
    pub turn: u8,
}

/// Плиточный уровень: занятые узлы по этажам.
#[derive(Clone, Debug, PartialEq)]
pub struct Tiles3 {
    pub desc: Tiles3Desc,
    /// Узлов по x и z (по самой длинной строке и числу строк).
    size: [usize; 2],
    /// Занятые узлы: этаж, потом j, потом i.
    nodes: Vec<Vec<bool>>,
}

impl Tiles3 {
    pub fn new(desc: &Tiles3Desc) -> Result<Self, String> {
        let ok = |v: f32| v.is_finite() && v > 0.0;
        if !ok(desc.cell) || !ok(desc.storey) || !ok(desc.wall.thick) || !ok(desc.floor.thick) {
            return Err("плитки: шаг, высота этажа и толщины — больше нуля".into());
        }
        if desc.wall.thick >= desc.cell || desc.floor.thick >= desc.storey {
            return Err("плитки: стена тоньше шага, пол тоньше этажа".into());
        }
        if desc.floors.is_empty() || desc.floors.len() > MAX_STOREYS {
            return Err(format!("плитки: этажей от 1 до {MAX_STOREYS}"));
        }
        let w = desc
            .floors
            .iter()
            .flatten()
            .map(|r| r.chars().count())
            .max()
            .unwrap_or(0);
        let h = desc.floors.iter().map(Vec::len).max().unwrap_or(0);
        if w == 0 || h == 0 || w > MAX_NODES || h > MAX_NODES {
            return Err(format!("плитки: узлов по стороне от 1 до {MAX_NODES}"));
        }
        let nodes = desc
            .floors
            .iter()
            .map(|rows| {
                let mut out = vec![false; w * h];
                for (j, row) in rows.iter().enumerate() {
                    for (i, c) in row.chars().enumerate() {
                        out[j * w + i] = !matches!(c, ' ' | '-');
                    }
                }
                out
            })
            .collect();
        Ok(Self {
            desc: desc.clone(),
            size: [w, h],
            nodes,
        })
    }

    /// Узлов по x и z.
    pub fn size(&self) -> [usize; 2] {
        self.size
    }

    pub fn storeys(&self) -> usize {
        self.nodes.len()
    }

    /// Занят ли узел (за краем и вне этажей — нет).
    pub fn node(&self, storey: usize, i: i32, j: i32) -> bool {
        let [w, h] = self.size;
        if i < 0 || j < 0 || i as usize >= w || j as usize >= h {
            return false;
        }
        self.nodes
            .get(storey)
            .is_some_and(|n| n[j as usize * w + i as usize])
    }

    /// Занять или освободить узел (для правки на ходу, 10.26). Возвращает, поменялся ли.
    pub fn set_node(&mut self, storey: usize, i: i32, j: i32, on: bool) -> bool {
        let [w, h] = self.size;
        if i < 0 || j < 0 || i as usize >= w || j as usize >= h || storey >= self.nodes.len() {
            return false;
        }
        let k = j as usize * w + i as usize;
        let was = self.nodes[storey][k];
        self.nodes[storey][k] = on;
        was != on
    }

    /// Маска узлов плитки (i, j) на этаже.
    pub fn mask(&self, storey: usize, i: i32, j: i32) -> u8 {
        let mut m = 0;
        for (k, [di, dj]) in CORNERS.iter().enumerate() {
            if self.node(storey, i + *di as i32, j + *dj as i32) {
                m |= 1 << k;
            }
        }
        m
    }

    /// Все непустые плитки всех этажей (с плитками у края, чтобы замкнуть внешние стены).
    pub fn tiles(&self) -> Vec<Tile> {
        let [w, h] = self.size;
        let mut out = Vec::new();
        for storey in 0..self.storeys() {
            for j in -1..h as i32 {
                for i in -1..w as i32 {
                    let mask = self.mask(storey, i, j);
                    if mask == 0 {
                        continue;
                    }
                    let (kind, turn) = kind_of(mask);
                    out.push(Tile {
                        i,
                        j,
                        storey,
                        mask,
                        kind,
                        turn,
                    });
                }
            }
        }
        out
    }

    /// Середина плитки (i, j) на этаже: x, y (верх пола), z.
    pub fn tile_center(&self, i: i32, j: i32, storey: usize) -> [f32; 3] {
        let d = &self.desc;
        [
            d.at[0] + (i as f32 + 0.5) * d.cell,
            d.at[1] + storey as f32 * d.storey,
            d.at[2] + (j as f32 + 0.5) * d.cell,
        ]
    }

    /// Нужна ли крыша над плиткой: узлы, занятые на этаже и пустые выше (маска).
    pub fn roof_mask(&self, storey: usize, i: i32, j: i32) -> u8 {
        if !self.desc.roof {
            return 0;
        }
        self.mask(storey, i, j) & !self.mask(storey + 1, i, j)
    }
}

/// Плитка в местных координатах (середина плитки в начале, y = 0 — верх пола): коробки
/// пола и стен как (середина, размер). Пол — четверти под занятыми узлами (слитые, где
/// можно), стены — от середины плитки к серединам краёв, где узлы края разные.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TileBoxes {
    pub floor: Vec<([f32; 3], [f32; 3])>,
    pub walls: Vec<([f32; 3], [f32; 3])>,
}

/// Коробки плитки по маске: шаг `cell`, стена толщиной `wall` и высотой `height`, пол
/// толщиной `floor`.
pub fn tile_boxes(mask: u8, cell: f32, wall: f32, height: f32, floor: f32) -> TileBoxes {
    let h = 0.5 * cell;
    let q = 0.5 * h;
    let mut out = TileBoxes::default();
    let on = |k: usize| mask & (1 << k) != 0;
    // Пол.
    let fy = -0.5 * floor;
    match mask & 0xF {
        0 => {}
        0b1111 => out.floor.push(([0.0, fy, 0.0], [cell, floor, cell])),
        _ => {
            // Две соседние четверти — одной коробкой.
            let mut used = [false; 4];
            for k in 0..4 {
                let n = (k + 1) % 4;
                if on(k) && on(n) && !used[k] && !used[n] && mask.count_ones() == 2 {
                    let [a, b] = [CORNERS[k], CORNERS[n]];
                    let cx = if a[0] == b[0] { sign(a[0]) * q } else { 0.0 };
                    let cz = if a[1] == b[1] { sign(a[1]) * q } else { 0.0 };
                    let sx = if a[0] == b[0] { h } else { cell };
                    let sz = if a[1] == b[1] { h } else { cell };
                    out.floor.push(([cx, fy, cz], [sx, floor, sz]));
                    used[k] = true;
                    used[n] = true;
                }
            }
            for k in 0..4 {
                if on(k) && !used[k] {
                    let [a, b] = CORNERS[k];
                    out.floor
                        .push(([sign(a) * q, fy, sign(b) * q], [h, floor, h]));
                }
            }
        }
    }
    // Стены: край k — между узлами k и k+1.
    let wy = 0.5 * height;
    let differs: Vec<usize> = (0..4).filter(|&k| on(k) != on((k + 1) % 4)).collect();
    // Середины краёв: 0 — z = −h, 1 — x = +h, 2 — z = +h, 3 — x = −h.
    let straight = differs.len() == 2 && (differs[0] + 2) % 4 == differs[1];
    if straight {
        // Прямая стена через всю плитку.
        if differs[0].is_multiple_of(2) {
            out.walls.push(([0.0, wy, 0.0], [wall, height, cell]));
        } else {
            out.walls.push(([0.0, wy, 0.0], [cell, height, wall]));
        }
    } else {
        let len = h + 0.5 * wall;
        let mid = 0.5 * (h - 0.5 * wall);
        for &e in &differs {
            out.walls.push(match e {
                0 => ([0.0, wy, -mid], [wall, height, len]),
                1 => ([mid, wy, 0.0], [len, height, wall]),
                2 => ([0.0, wy, mid], [wall, height, len]),
                _ => ([-mid, wy, 0.0], [len, height, wall]),
            });
        }
    }
    out
}

fn sign(v: usize) -> f32 {
    if v == 0 { -1.0 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(floors: Vec<Vec<&str>>) -> Tiles3Desc {
        Tiles3Desc {
            at: [0.0; 3],
            cell: 2.0,
            storey: 3.0,
            wall: Tiles3Part {
                material: "стена".into(),
                thick: 0.2,
            },
            floor: Tiles3Part {
                material: "пол".into(),
                thick: 0.2,
            },
            roof: true,
            floors: floors
                .into_iter()
                .map(|f| f.into_iter().map(String::from).collect())
                .collect(),
        }
    }

    #[test]
    fn sixteen_masks_make_six_kinds_in_four_turns() {
        let mut kinds = std::collections::BTreeSet::new();
        for m in 0..16u8 {
            let (k, r) = kind_of(m);
            kinds.insert(k);
            // Поворот образца даёт ту же маску.
            let canon = match k {
                TileKind::Empty => 0,
                TileKind::Outer => 1,
                TileKind::Straight => 3,
                TileKind::Diagonal => 5,
                TileKind::Inner => 7,
                TileKind::Full => 15,
            };
            assert_eq!(rotate(canon, r), m, "маска {m:04b}");
        }
        assert_eq!(kinds.len(), 6);
    }

    #[test]
    fn a_room_closes_its_walls_in_the_corners() {
        // Комната 3 × 2 клетки: узлы 4 × 3.
        let t = Tiles3::new(&desc(vec![vec!["....", "....", "...."]])).unwrap();
        assert_eq!(t.size(), [4, 3]);
        let tiles = t.tiles();
        let count = |k: TileKind| tiles.iter().filter(|t| t.kind == k).count();
        // Внутри 3 × 2 пола, по краям прямые стены, в углах — внешние углы.
        assert_eq!(count(TileKind::Full), 6);
        assert_eq!(count(TileKind::Outer), 4);
        assert_eq!(count(TileKind::Straight), 2 * 3 + 2 * 2);
        assert_eq!(count(TileKind::Inner) + count(TileKind::Diagonal), 0);
        // Угол (−1, −1): занят только узел (0, 0) — его узел 2 в плитке.
        let corner = tiles.iter().find(|t| (t.i, t.j) == (-1, -1)).unwrap();
        assert_eq!(corner.mask, 0b0100);
        let b = tile_boxes(corner.mask, 2.0, 0.2, 2.8, 0.2);
        // Четверть пола в сторону +x, +z и две половинки стены, сходящиеся в середине.
        assert_eq!(b.floor, vec![([0.5, -0.1, 0.5], [1.0, 0.2, 1.0])]);
        assert_eq!(b.walls.len(), 2);
        // Стены из двух половинок перекрываются в середине на толщину: угол замкнут.
        for (c, s) in &b.walls {
            let lo = [c[0] - s[0] / 2.0, c[2] - s[2] / 2.0];
            assert!(lo[0] <= -0.1 + 1e-6 && lo[1] <= -0.1 + 1e-6, "{c:?} {s:?}");
        }
        // Прямая стена — одна коробка через всю плитку.
        let edge = tiles.iter().find(|t| (t.i, t.j) == (0, -1)).unwrap();
        let b = tile_boxes(edge.mask, 2.0, 0.2, 2.8, 0.2);
        assert_eq!(b.walls, vec![([0.0, 1.4, 0.0], [2.0, 2.8, 0.2])]);
        assert_eq!(b.floor, vec![([0.0, -0.1, 0.5], [2.0, 0.2, 1.0])]);
    }

    #[test]
    fn an_l_room_gets_an_inner_corner_and_a_roof() {
        let t = Tiles3::new(&desc(vec![vec!["...", "...", "..   "]])).unwrap();
        let tiles = t.tiles();
        assert_eq!(
            tiles.iter().filter(|t| t.kind == TileKind::Inner).count(),
            1
        );
        // Крыша: этажа выше нет — над всеми занятыми узлами.
        assert_eq!(t.roof_mask(0, 0, 0), 0b1111);
        assert_eq!(t.roof_mask(0, 5, 5), 0);
        // Узел можно освободить: соседние плитки меняют вид.
        let mut t = t;
        assert!(t.set_node(0, 1, 1, false));
        assert_eq!(t.mask(0, 0, 0), 0b1011);
        assert!(Tiles3::new(&desc(vec![])).is_err());
    }
}
