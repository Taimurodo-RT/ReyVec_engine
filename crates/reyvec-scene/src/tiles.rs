//! Уровень из тайлов (6.4): клетки, нарисованные буквами в файле сцены.
//!
//! ```text
//! tiles: (cell: 0.1, color: "#45403b", edge: "#8a7a62", rows: [
//!     "..........",
//!     "....==....",
//!     "../##\..##",
//!     "##########",
//! ])
//! ```
//!
//! `#` — сплошной блок, `/` и `\` — склоны по 45°, `=` — доска (держит только сверху),
//! `.` или пробел — пусто. Левый верхний угол сетки — место предмета, строки идут вниз.
//!
//! Из клеток получаются векторные фигуры и твёрдое для персонажа. Соседние блоки
//! сливаются в большие прямоугольники: и фигур, и твёрдых прямоугольников во много раз
//! меньше, чем клеток, а персонаж не цепляется за швы между клетками. Блоки под склоном
//! становятся частью склона (столбик до низа), иначе их углы торчали бы из склона
//! ступеньками.

use serde::Deserialize;

use crate::{Hex, ShapeDesc};

/// Описание уровня из тайлов в файле сцены.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TilesDesc {
    /// Размер клетки.
    pub cell: f64,
    /// Цвет блоков и склонов.
    pub color: Hex,
    /// Цвет кромки поверху (камень, мох); без него кромки нет.
    #[serde(default)]
    pub edge: Option<Hex>,
    /// Цвет досок `=`; без него — как у блоков.
    #[serde(default)]
    pub plank: Option<Hex>,
    /// Строки клеток сверху вниз.
    pub rows: Vec<String>,
    /// Набор с правилами подстановки (Кб.10, тот же формат `.rkit`, что у блоков 3D):
    /// вид клеток подбирают его правила по соседям — трава поверху, углы, внутренние
    /// углы, — а твёрдое остаётся по буквам (`#`, `=`, `/`, `\`). Буквы набора, которых
    /// нет среди этих, — украшения без твёрдого. Детали набора — фигуры уровня 2D
    /// (`Rect`, `Circle`, `Polygon`, `Line`, `Path`) в метрах от середины клетки.
    #[serde(default)]
    pub kit: Option<String>,
    /// Число случайности для вариантов правил набора.
    #[serde(default)]
    pub seed: u64,
    /// Фигуры, разложенные набором ([`TilesDesc::lay_kit`]).
    #[serde(skip)]
    laid: Option<Vec<ShapeDesc>>,
    /// Буквы набора без твёрдого (украшения).
    #[serde(skip)]
    decor: Vec<char>,
}

/// Деталь набора в место `at` с поворотом `turn` (градусы против часовой): её
/// собственное место поворачивается вокруг середины клетки вместе с ней.
fn place(shape: &ShapeDesc, at: (f64, f64), turn: f64) -> ShapeDesc {
    let (sin, cos) = turn.to_radians().sin_cos();
    let moved = |p: &mut (f64, f64)| {
        *p = (at.0 + p.0 * cos - p.1 * sin, at.1 + p.0 * sin + p.1 * cos);
    };
    let mut out = shape.clone();
    match &mut out {
        ShapeDesc::Rect { at, angle, .. }
        | ShapeDesc::Polygon { at, angle, .. }
        | ShapeDesc::Line { at, angle, .. }
        | ShapeDesc::Path { at, angle, .. } => {
            moved(at);
            *angle += turn;
        }
        ShapeDesc::Circle { at, .. } => moved(at),
    }
    out
}

/// Наборы тайлов (Кб.10) у всех предметов сцены и их детей.
pub(crate) fn lay_kits(
    nodes: &mut [crate::NodeDesc],
    dir: Option<&std::path::Path>,
) -> Result<(), String> {
    for n in nodes {
        if let Some(t) = &mut n.tiles {
            t.lay_kit(dir)
                .map_err(|e| format!("предмет «{}», tiles: {e}", n.name))?;
        }
        lay_kits(&mut n.children, dir)?;
    }
    Ok(())
}

/// Самая большая сетка: строк × столбцов.
const MAX_CELLS: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Empty,
    Block,
    Plank,
    Up,
    Down,
}

impl Cell {
    fn slope(self) -> bool {
        matches!(self, Self::Up | Self::Down)
    }
}

/// Твёрдое из тайлов: середина, половины сторон, доска ли и подъём склона (0 — не склон).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TileSolid {
    pub at: [f64; 2],
    pub half: [f64; 2],
    pub oneway: bool,
    pub slope: f64,
}

/// Готовый уровень: фигуры и твёрдое в координатах предмета.
#[derive(Debug, Default)]
pub(crate) struct TileLevel {
    pub shapes: Vec<ShapeDesc>,
    pub solids: Vec<TileSolid>,
}

impl TilesDesc {
    pub(crate) fn check(&self) -> Result<(), String> {
        self.grid().map(|_| ())
    }

    fn grid(&self) -> Result<Vec<Vec<Cell>>, String> {
        if !(self.cell.is_finite() && self.cell > 0.0 && self.cell <= 100.0) {
            return Err(format!(
                "cell {} — нужно больше 0 и не больше 100",
                self.cell
            ));
        }
        if self.rows.is_empty() {
            return Err("rows пустой — нужна хотя бы одна строка клеток".into());
        }
        let mut total = 0;
        let mut grid = Vec::with_capacity(self.rows.len());
        for (r, row) in self.rows.iter().enumerate() {
            let mut cells = Vec::new();
            for (c, ch) in row.chars().enumerate() {
                cells.push(match ch {
                    '#' => Cell::Block,
                    '=' => Cell::Plank,
                    '/' => Cell::Up,
                    '\\' => Cell::Down,
                    '.' | ' ' => Cell::Empty,
                    c if self.decor.contains(&c) => Cell::Empty,
                    other => {
                        return Err(format!(
                            "строка {}, клетка {}: «{other}» — бывают # (блок), / и \\ (склоны), \
                             = (доска), . или пробел (пусто)",
                            r + 1,
                            c + 1
                        ));
                    }
                });
            }
            total += cells.len();
            if total > MAX_CELLS {
                return Err(format!("больше {MAX_CELLS} клеток"));
            }
            grid.push(cells);
        }
        Ok(grid)
    }

    /// Читает набор `kit` (путь от папки сцены `dir`) и раскладывает по нему вид клеток
    /// (Кб.10). Клетка `(столбец, строка)` — клетка сетки блоков `[x, 0, z]`: верхняя
    /// строка образца правила — клетки выше, четверть оборота поворачивает деталь против
    /// часовой. Клетка без правила — красный квадрат.
    pub(crate) fn lay_kit(&mut self, dir: Option<&std::path::Path>) -> Result<(), String> {
        let Some(name) = &self.kit else {
            return Ok(());
        };
        let path = dir.map_or_else(|| std::path::PathBuf::from(name), |d| d.join(name));
        let text = std::fs::read_to_string(&path).map_err(|e| format!("kit «{name}»: {e}"))?;
        let kit: reyvec_blocks::Kit<ShapeDesc, serde::de::IgnoredAny> = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(&text)
            .map_err(|e| format!("kit «{name}»: {e}"))?;
        let rules = kit.rules().map_err(|e| format!("kit «{name}»: {e}"))?;
        let s = self.cell;
        if (f64::from(kit.cell[0]) - s).abs() > 1e-4 || (f64::from(kit.cell[2]) - s).abs() > 1e-4 {
            return Err(format!(
                "kit «{name}»: набор для клетки {} × {}, а у тайлов cell {s}",
                kit.cell[0], kit.cell[2]
            ));
        }
        self.decor = kit
            .labels
            .iter()
            .filter_map(|l| l.char.chars().next())
            .filter(|c| !matches!(c, '#' | '=' | '/' | '\\'))
            .collect();
        // Пусто в тайлах — точка или пробел; у сетки блоков — только пробел.
        let entry = reyvec_blocks::BlocksEntry {
            kit: name.clone(),
            at: [0.0; 3],
            seed: self.seed,
            legend: Default::default(),
            floors: vec![reyvec_blocks::FloorEntry {
                level: 0,
                rows: self.rows.iter().map(|r| r.replace('.', " ")).collect(),
            }],
            pinned: Vec::new(),
        };
        let grid = rules
            .grid(&entry)
            .map_err(|e| format!("kit «{name}»: {e}"))?;
        let layout = rules
            .layout(&grid, self.seed, &[])
            .map_err(|e| format!("kit «{name}»: {e}"))?;
        let mut laid = Vec::new();
        for p in &layout.placed {
            let piece = &kit.pieces[p.piece];
            let at = (f64::from(p.at[0]), -f64::from(p.at[2]));
            laid.push(place(&piece.shape, at, f64::from(p.turn)));
        }
        for c in &layout.missing {
            let side = s * 0.6;
            laid.push(ShapeDesc::Rect {
                at: ((c[0] as f64 + 0.5) * s, -(c[2] as f64 + 0.5) * s),
                size: (side, side),
                angle: 0.0,
                corner: side * 0.1,
                color: Hex::parse("#e61410").expect("цвет"),
                stroke: None,
                solid: false,
                oneway: false,
            });
        }
        self.laid = Some(laid);
        Ok(())
    }

    /// Фигуры и твёрдое уровня.
    pub(crate) fn build(&self) -> Result<TileLevel, String> {
        let grid = self.grid()?;
        let at = |r: usize, c: usize| {
            grid.get(r)
                .and_then(|row| row.get(c))
                .copied()
                .unwrap_or(Cell::Empty)
        };
        let rows = grid.len();
        let cols = grid.iter().map(Vec::len).max().unwrap_or(0);
        let s = self.cell;
        // Клетка (r, c): x от c·s до (c+1)·s, y от −(r+1)·s до −r·s.
        let rect = |r0: usize, c0: usize, r1: usize, c1: usize| -> ([f64; 2], [f64; 2]) {
            let (x0, x1) = (c0 as f64 * s, c1 as f64 * s);
            let (y1, y0) = (-(r0 as f64) * s, -(r1 as f64) * s);
            (
                [(x0 + x1) * 0.5, (y0 + y1) * 0.5],
                [(x1 - x0) * 0.5, (y1 - y0) * 0.5],
            )
        };

        // Блоки под склонами: часть склона, а не отдельное твёрдое.
        let mut under = vec![vec![false; cols]; rows];
        for r in 1..rows {
            let (done, rest) = under.split_at_mut(r);
            let above = &done[r - 1];
            for (c, u) in rest[0].iter_mut().enumerate() {
                *u = at(r, c) == Cell::Block && (at(r - 1, c).slope() || above[c]);
            }
        }
        let is_under = |r: usize, c: usize| under.get(r).and_then(|row| row.get(c)) == Some(&true);

        let mut level = TileLevel::default();
        let color = self.color;
        // Вид от набора (Кб.10): фигуры уже разложены, своих не рисуем.
        let drawn = self.laid.is_some();
        if let Some(laid) = &self.laid {
            level.shapes.extend(laid.iter().cloned());
        }
        let mut shapes = Vec::new();
        // Фигуры блоков: все блоки, слитые в прямоугольники.
        for (r0, c0, r1, c1) in merge(rows, cols, |r, c| at(r, c) == Cell::Block) {
            let (center, half) = rect(r0, c0, r1, c1);
            shapes.push(ShapeDesc::Rect {
                at: (center[0], center[1]),
                size: (half[0] * 2.0, half[1] * 2.0),
                angle: 0.0,
                corner: 0.0,
                color,
                stroke: None,
                solid: false,
                oneway: false,
            });
        }
        // Твёрдое блоков: без тех, что под склонами.
        for (r0, c0, r1, c1) in merge(rows, cols, |r, c| {
            at(r, c) == Cell::Block && !is_under(r, c)
        }) {
            let (center, half) = rect(r0, c0, r1, c1);
            level.solids.push(TileSolid {
                at: center,
                half,
                oneway: false,
                slope: 0.0,
            });
        }
        // Склоны: треугольник и твёрдый столбик до низа блоков под ним.
        for r in 0..rows {
            for c in 0..cols {
                let cell = at(r, c);
                if !cell.slope() {
                    continue;
                }
                let (x0, y0) = (c as f64 * s, -((r + 1) as f64) * s);
                // Точки от угла клетки: все склоны одного направления — одна форма.
                let tip = if cell == Cell::Up { (s, s) } else { (0.0, s) };
                shapes.push(ShapeDesc::Polygon {
                    points: vec![(0.0, 0.0), (s, 0.0), tip],
                    at: (x0, y0),
                    angle: 0.0,
                    color,
                    stroke: None,
                    solid: false,
                    oneway: false,
                });
                let mut bottom = r + 1;
                while is_under(bottom, c) {
                    bottom += 1;
                }
                let (center, half) = rect(r, c, bottom, c + 1);
                level.solids.push(TileSolid {
                    at: center,
                    half,
                    oneway: false,
                    slope: if cell == Cell::Up { s } else { -s },
                });
            }
        }
        // Доски: подряд в строке — одна доска у верха клеток.
        let plank = self.plank.unwrap_or(color);
        let thick = s * 0.25;
        for (r, c0, c1) in runs(rows, cols, |r, c| at(r, c) == Cell::Plank) {
            let (x0, x1) = (c0 as f64 * s, c1 as f64 * s);
            let top = -(r as f64) * s;
            let center = [(x0 + x1) * 0.5, top - thick * 0.5];
            let half = [(x1 - x0) * 0.5, thick * 0.5];
            shapes.push(ShapeDesc::Rect {
                at: (center[0], center[1]),
                size: (half[0] * 2.0, thick),
                angle: 0.0,
                corner: thick * 0.3,
                color: plank,
                stroke: None,
                solid: false,
                oneway: false,
            });
            level.solids.push(TileSolid {
                at: center,
                half,
                oneway: true,
                slope: 0.0,
            });
        }
        // Кромка по открытому верху блоков и по склонам.
        if let Some(edge) = self.edge {
            let width = s * 0.15;
            let open =
                |r: usize, c: usize| r == 0 || matches!(at(r - 1, c), Cell::Empty | Cell::Plank);
            // Точки от начала линии: одинаковые кромки — одна форма.
            let mut line = |from: (f64, f64), to: (f64, f64)| {
                shapes.push(ShapeDesc::Line {
                    points: vec![(0.0, 0.0), (to.0 - from.0, to.1 - from.1)],
                    width,
                    at: from,
                    angle: 0.0,
                    color: edge,
                    solid: false,
                    oneway: false,
                });
            };
            for (r, c0, c1) in runs(rows, cols, |r, c| at(r, c) == Cell::Block && open(r, c)) {
                let y = -(r as f64) * s;
                line((c0 as f64 * s, y), (c1 as f64 * s, y));
            }
            for r in 0..rows {
                for c in 0..cols {
                    let (x0, x1) = (c as f64 * s, (c + 1) as f64 * s);
                    let (y0, y1) = (-((r + 1) as f64) * s, -(r as f64) * s);
                    match at(r, c) {
                        Cell::Up => line((x0, y0), (x1, y1)),
                        Cell::Down => line((x0, y1), (x1, y0)),
                        _ => {}
                    }
                }
            }
        }
        if !drawn {
            level.shapes.extend(shapes);
        }
        Ok(level)
    }
}

/// Подряд идущие клетки в строках: (строка, первый столбец, столбец после последнего).
fn runs(
    rows: usize,
    cols: usize,
    take: impl Fn(usize, usize) -> bool,
) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for r in 0..rows {
        let mut c = 0;
        while c < cols {
            if take(r, c) {
                let c0 = c;
                while c < cols && take(r, c) {
                    c += 1;
                }
                out.push((r, c0, c));
            } else {
                c += 1;
            }
        }
    }
    out
}

/// Клетки, слитые в прямоугольники: сначала вправо, потом вниз, пока вся полоса той же
/// ширины годится. Возвращает (строка, столбец, строка после, столбец после).
fn merge(
    rows: usize,
    cols: usize,
    take: impl Fn(usize, usize) -> bool,
) -> Vec<(usize, usize, usize, usize)> {
    let mut used = vec![vec![false; cols]; rows];
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            if used[r][c] || !take(r, c) {
                continue;
            }
            let mut c1 = c;
            while c1 < cols && !used[r][c1] && take(r, c1) {
                c1 += 1;
            }
            let mut r1 = r + 1;
            while r1 < rows && (c..c1).all(|k| !used[r1][k] && take(r1, k)) {
                r1 += 1;
            }
            for row in used.iter_mut().take(r1).skip(r) {
                for u in row.iter_mut().take(c1).skip(c) {
                    *u = true;
                }
            }
            out.push((r, c, r1, c1));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(rows: &[&str]) -> TilesDesc {
        TilesDesc {
            cell: 0.1,
            color: Hex::parse("#445566").unwrap(),
            edge: Some(Hex::parse("#887766").unwrap()),
            plank: None,
            rows: rows.iter().map(|r| (*r).to_string()).collect(),
            kit: None,
            seed: 0,
            laid: None,
            decor: Vec::new(),
        }
    }

    fn scenes() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes")
    }

    /// Уровень по набору «Травяной склон» (клетка 0,25).
    fn by_kit(rows: &[&str]) -> TileLevel {
        let mut d = desc(rows);
        d.cell = 0.25;
        d.kit = Some("наборы-2d/травяной-склон.rkit".into());
        d.lay_kit(Some(&scenes())).unwrap();
        d.build().unwrap()
    }

    fn colored(level: &TileLevel, hex: &str) -> usize {
        let c = Hex::parse(hex).unwrap();
        level
            .shapes
            .iter()
            .filter(|s| match s {
                ShapeDesc::Rect { color, .. }
                | ShapeDesc::Circle { color, .. }
                | ShapeDesc::Polygon { color, .. }
                | ShapeDesc::Line { color, .. }
                | ShapeDesc::Path { color, .. } => *color == c,
            })
            .count()
    }

    #[test]
    fn kit_grows_grass_on_top_and_keeps_the_solids() {
        // Холмик в три клетки на полу в пять.
        let rows = ["..ц..", ".###.", "#####"];
        let level = by_kit(&rows);
        // Трава: три клетки холмика и две крайние клетки пола (над ними воздух).
        let grass = level
            .shapes
            .iter()
            .filter(|s| {
                matches!(s, ShapeDesc::Rect { size, color, .. }
                if (size.1 - 0.06).abs() < 1e-6 && *color == Hex::parse("#62a03c").unwrap())
            })
            .count();
        assert_eq!(grass, 5);
        // Трава на верхней кромке клетки: холмик — строка 1 (середина y = −0,375).
        let tops: Vec<(f64, f64)> = level
            .shapes
            .iter()
            .filter_map(|s| match s {
                ShapeDesc::Rect { at, size, .. } if (size.1 - 0.06).abs() < 1e-6 => Some(*at),
                _ => None,
            })
            .collect();
        assert!(
            tops.iter()
                .any(|t| (t.0 - 0.625).abs() < 1e-6 && (t.1 + 0.275).abs() < 1e-6),
            "{tops:?}"
        );
        // Кончики травы: края холмика и края пола под ним.
        assert_eq!(
            level
                .shapes
                .iter()
                .filter(|s| matches!(s, ShapeDesc::Circle { r, .. } if (r - 0.035).abs() < 1e-6))
                .count(),
            4
        );
        // Цветы стоят, но твёрдое — то же, что без набора: цветы не твёрдые.
        assert_eq!(colored(&level, "#e86aa0"), 1);
        let plain = desc(&[".....", ".###.", "#####"]);
        let mut plain = plain;
        plain.cell = 0.25;
        assert_eq!(level.solids, plain.build().unwrap().solids);
    }

    #[test]
    fn kit_draws_slopes_and_planks_by_its_pieces() {
        let level = by_kit(&["=./\\", "#####"]);
        assert_eq!(colored(&level, "#8a5a33"), 1, "доска");
        // Два склона: треугольник и трава вдоль него.
        assert_eq!(
            level
                .shapes
                .iter()
                .filter(|s| matches!(s, ShapeDesc::Polygon { .. }))
                .count(),
            2
        );
        assert_eq!(
            level
                .shapes
                .iter()
                .filter(|s| matches!(s, ShapeDesc::Line { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn kit_with_another_cell_size_is_refused() {
        let mut d = desc(&["##"]);
        d.kit = Some("наборы-2d/травяной-склон.rkit".into());
        let err = d.lay_kit(Some(&scenes())).unwrap_err();
        assert!(err.contains("cell 0.1"), "{err}");
    }

    #[test]
    fn autotiles_scene_loads() {
        let path = scenes().join("autotiles.rscene");
        let text = std::fs::read_to_string(&path).unwrap();
        let file = crate::SceneFile::parse_in(&text, Some(&scenes())).unwrap();
        let tiles = file
            .nodes
            .iter()
            .find_map(|n| n.tiles.as_ref())
            .expect("тайлы");
        let level = tiles.build().unwrap();
        assert!(level.shapes.len() > 100, "{}", level.shapes.len());
        // Ни одной клетки без правила (красного квадрата).
        assert_eq!(colored(&level, "#e61410"), 0);
    }

    #[test]
    fn blocks_merge_into_few_rectangles() {
        let level = desc(&["....", "####", "####"]).build().unwrap();
        assert_eq!(level.solids.len(), 1);
        let s = level.solids[0];
        assert!((s.at[0] - 0.2).abs() < 1e-12 && (s.at[1] + 0.2).abs() < 1e-12);
        assert!((s.half[0] - 0.2).abs() < 1e-12 && (s.half[1] - 0.1).abs() < 1e-12);
        // Прямоугольник и кромка поверху.
        assert_eq!(level.shapes.len(), 2);
    }

    #[test]
    fn slopes_swallow_blocks_beneath() {
        let level = desc(&["../.", "./##", "/###", "####"]).build().unwrap();
        let slopes: Vec<_> = level.solids.iter().filter(|s| s.slope != 0.0).collect();
        assert_eq!(slopes.len(), 3);
        // Склон в строке 0 (столбец 2): столбик до самого низа.
        let tall = slopes
            .iter()
            .find(|s| (s.at[0] - 0.25).abs() < 1e-12)
            .unwrap();
        assert!((tall.half[1] - 0.2).abs() < 1e-12, "{tall:?}");
        assert!((tall.at[1] + 0.2).abs() < 1e-12, "{tall:?}");
        assert!((tall.slope - 0.1).abs() < 1e-12);
        // Твёрдый блок остался только справа от склонов.
        let blocks: Vec<_> = level.solids.iter().filter(|s| s.slope == 0.0).collect();
        assert_eq!(blocks.len(), 1);
        assert!((blocks[0].at[0] - 0.35).abs() < 1e-12, "{:?}", blocks[0]);
    }

    #[test]
    fn planks_are_thin_and_oneway() {
        let level = desc(&["==.==="]).build().unwrap();
        let planks: Vec<_> = level.solids.iter().filter(|s| s.oneway).collect();
        assert_eq!(planks.len(), 2);
        assert!((planks[1].half[0] - 0.15).abs() < 1e-12);
        assert!((planks[1].at[1] + planks[1].half[1]).abs() < 1e-12);
    }

    #[test]
    fn bad_cell_is_named() {
        let err = desc(&["##", "#x"]).check().unwrap_err();
        assert!(err.contains("строка 2, клетка 2"), "{err}");
    }
}
