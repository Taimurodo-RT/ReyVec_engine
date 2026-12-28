//! Стенд всех случаев и «Почему тут это?» (Кб.5).
//!
//! Стенд: для метки — шестнадцать маленьких островков, в каждом клетка с меткой в
//! середине и та же метка с каких-то из четырёх сторон (ни одной, одна, угол, прямая,
//! буква «Т», крест — во всех поворотах). Набор раскладывается на стенде, как в уровне:
//! клетка, к которой не подошло ни одно правило, — красный куб. Из такого случая одной
//! кнопкой делается правило.
//!
//! «Почему тут это?»: клетка уровня, её соседи словами образца и правила, которые
//! поставили в неё детали. Правила по углам (Кб.7в) ставят детали в углы клеток: клетке
//! засчитываются угловые детали всех четырёх её углов.

use reyvec_blocks::{BlocksEntry, Grid, Layout, Rules};

use super::blocks_edit::SceneKit;
use super::kit_edit::Pattern;

/// Шаг островков стенда: островок 3 × 3 и клетка зазора.
const PITCH: i32 = 4;

/// Стороны случая: дальняя (−z), правая (+x), ближняя (+z), левая (−x).
pub(crate) type Sides = [bool; 4];

/// Сдвиги к сторонам в том же порядке.
const SIDE: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

/// Случай стенда: где его середина и какие правила в неё что-то поставили.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Case {
    pub sides: Sides,
    /// Середина островка `(x, этаж, z)` на стенде.
    pub cell: [i32; 3],
    /// Правила, сработавшие в середине (по порядку набора).
    pub rules: Vec<usize>,
}

impl Case {
    /// Ни одно правило не подошло — на стенде красный куб.
    pub fn missing(&self) -> bool {
        self.rules.is_empty()
    }

    /// Образец «этого этажа» для правила из случая.
    pub fn near(&self, label: &str) -> Pattern {
        let mut p: Pattern = Default::default();
        for row in p.iter_mut() {
            for w in row.iter_mut() {
                *w = "*".into();
            }
        }
        for (k, d) in SIDE.iter().enumerate() {
            p[(d[1] + 1) as usize][(d[0] + 1) as usize] = if self.sides[k] {
                label.to_owned()
            } else {
                "_".into()
            };
        }
        p[1][1] = "@".into();
        p
    }
}

/// Все шестнадцать сочетаний сторон, по числу соседей.
pub(crate) fn all_sides() -> Vec<Sides> {
    let mut out: Vec<Sides> = (0u8..16)
        .map(|m| [m & 1 != 0, m & 2 != 0, m & 4 != 0, m & 8 != 0])
        .collect();
    out.sort_by_key(|s| s.iter().filter(|&&b| b).count());
    out
}

/// Сетка стенда для метки `label` (номер в наборе): островки четыре в ряд.
pub(crate) fn stand_grid(label: u16) -> (Grid, Vec<(Sides, [i32; 3])>) {
    let mut grid = Grid::default();
    let mut cases = Vec::new();
    for (i, sides) in all_sides().into_iter().enumerate() {
        let (ix, iz) = (i as i32 % 4, i as i32 / 4);
        let c = [ix * PITCH + 1, 0, iz * PITCH + 1];
        grid.set(c, Some(label));
        for (k, d) in SIDE.iter().enumerate() {
            if sides[k] {
                grid.set([c[0] + d[0], 0, c[2] + d[1]], Some(label));
            }
        }
        cases.push((sides, c));
    }
    (grid, cases)
}

/// Строки букв стенда (этаж 0) для окна уровня.
pub(crate) fn stand_rows(grid: &Grid, chars: &[char]) -> Vec<String> {
    let cells = grid.cells();
    let w = cells.iter().map(|(c, _)| c[0]).max().unwrap_or(0) + 1;
    let d = cells.iter().map(|(c, _)| c[2]).max().unwrap_or(0) + 1;
    let mut rows = vec![vec![' '; w as usize]; d as usize];
    for (c, l) in cells {
        rows[c[2] as usize][c[0] as usize] = chars.get(l as usize).copied().unwrap_or('?');
    }
    rows.into_iter()
        .map(|r| r.into_iter().collect::<String>().trim_end().to_owned())
        .collect()
}

/// Случаи стенда метки `label` с правилами, которые в них сработали.
pub(crate) fn cases(rules: &Rules, label: u16) -> Result<Vec<Case>, String> {
    let (grid, cases) = stand_grid(label);
    let layout = rules.layout(&grid, 0, &[])?;
    Ok(cases
        .into_iter()
        .map(|(sides, cell)| Case {
            sides,
            cell,
            rules: rules_at(rules, &layout, cell),
        })
        .collect())
}

/// Четыре угла клетки (номера углов, как у [`reyvec_blocks::Placed::cell`] правил по
/// углам).
fn corners_of(cell: [i32; 3]) -> [[i32; 3]; 4] {
    [[0, 0], [1, 0], [0, 1], [1, 1]].map(|[dx, dz]| [cell[0] + dx, cell[1], cell[2] + dz])
}

/// Деталь поставлена ради клетки `cell`: правилом клетки — в неё, правилом по углам —
/// в один из её углов.
fn for_cell(rules: &Rules, p: &reyvec_blocks::Placed, cell: [i32; 3]) -> bool {
    match p.rule {
        Some(r) if rules.corner_rule(r) => corners_of(cell).contains(&p.cell),
        _ => p.cell == cell,
    }
}

/// Правила, поставившие детали в клетку или в её углы (без повторов, по порядку набора).
fn rules_at(rules: &Rules, layout: &Layout, cell: [i32; 3]) -> Vec<usize> {
    let mut out: Vec<usize> = layout
        .placed
        .iter()
        .filter(|p| for_cell(rules, p, cell))
        .filter_map(|p| p.rule)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Ответ «Почему тут это?» о клетке уровня.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Why {
    pub cell: [i32; 3],
    /// Метка клетки (`None` — клетка пустая).
    pub label: Option<String>,
    /// Соседи словами образца: этаж ниже, этот (в середине «@»), выше.
    pub below: Pattern,
    pub near: Pattern,
    pub above: Pattern,
    /// Правила, поставившие детали, и имена деталей каждого.
    pub placed: Vec<(usize, Vec<String>)>,
    /// Правила по углам (Кб.7в), поставившие детали в углы клетки, и имена деталей.
    pub corners: Vec<(usize, Vec<String>)>,
    /// Клетка закреплена вручную (`pinned`).
    pub pinned: bool,
    /// Закреплённая деталь и поворот (пустое имя — ничего).
    pub pin: Option<(String, f32)>,
}

impl Why {
    /// Ни одно правило не подошло (и клетка не закреплена).
    pub fn missing(&self) -> bool {
        self.label.is_some() && self.placed.is_empty() && self.corners.is_empty() && !self.pinned
    }
}

/// «Почему тут это?» для клетки `cell` сетки `entry` набора `kit`.
pub(crate) fn why(kit: &SceneKit, entry: &BlocksEntry, cell: [i32; 3]) -> Result<Why, String> {
    let rules = kit.rules()?;
    let grid = rules.grid(entry)?;
    let layout = rules.layout(&grid, entry.seed, &entry.pinned)?;
    let low = grid.cells().iter().map(|(c, _)| c[1]).min().unwrap_or(0);
    let word = |c: [i32; 3]| -> String {
        match grid.get(c) {
            Some(l) => rules.labels.get(l as usize).cloned().unwrap_or_default(),
            None if c[1] < low => reyvec_blocks::GROUND.to_owned(),
            None => "_".to_owned(),
        }
    };
    let layer = |dy: i32| -> Pattern {
        let mut p: Pattern = Default::default();
        for (z, row) in p.iter_mut().enumerate() {
            for (x, w) in row.iter_mut().enumerate() {
                *w = word([cell[0] + x as i32 - 1, cell[1] + dy, cell[2] + z as i32 - 1]);
            }
        }
        p
    };
    let mut near = layer(0);
    near[1][1] = "@".into();
    let mut placed: Vec<(usize, Vec<String>)> = Vec::new();
    let mut corners: Vec<(usize, Vec<String>)> = Vec::new();
    for p in layout.placed.iter().filter(|p| for_cell(&rules, p, cell)) {
        let Some(r) = p.rule else { continue };
        let name = rules.pieces().get(p.piece).cloned().unwrap_or_default();
        let list = if rules.corner_rule(r) {
            &mut corners
        } else {
            &mut placed
        };
        match list.iter_mut().find(|(i, _)| *i == r) {
            Some((_, v)) => v.push(name),
            None => list.push((r, vec![name])),
        }
    }
    placed.sort_by_key(|(r, _)| *r);
    corners.sort_by_key(|(r, _)| *r);
    Ok(Why {
        cell,
        label: grid
            .get(cell)
            .and_then(|l| rules.labels.get(l as usize).cloned()),
        below: layer(-1),
        near,
        above: layer(1),
        placed,
        corners,
        pinned: entry.pinned.iter().any(|p| p.cell == cell),
        pin: entry
            .pinned
            .iter()
            .find(|p| p.cell == cell)
            .map(|p| (p.piece.clone(), p.turn)),
    })
}

/// Урок из закреплённой клетки (Кб.6, «Научить по примеру»): правило для её метки с
/// образцом по сторонам этого этажа (углы — что угодно) и закреплённой деталью.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Lesson {
    pub on: String,
    pub near: Pattern,
    pub place: Vec<reyvec_blocks::Place>,
    pub name: String,
}

impl Why {
    /// Урок из клетки, если она закреплена и в ней есть метка.
    pub fn lesson(&self) -> Option<Lesson> {
        let (piece, turn) = self.pin.clone()?;
        let on = self.label.clone()?;
        let mut near = self.near.clone();
        for (z, x) in [(0, 0), (0, 2), (2, 0), (2, 2)] {
            near[z][x] = "*".into();
        }
        let place = if piece.is_empty() {
            Vec::new()
        } else {
            vec![reyvec_blocks::Place {
                piece: piece.clone(),
                at: [0.0; 3],
                turn,
            }]
        };
        let what = if piece.is_empty() {
            "пусто".to_owned()
        } else {
            piece
        };
        let [x, y, z] = self.cell;
        Some(Lesson {
            name: format!("{on}: по примеру {x}·{y}·{z} → {what}"),
            on,
            near,
            place,
        })
    }
}

/// Уроки из всех закреплённых клеток сетки (без повторов).
pub(crate) fn lessons(kit: &SceneKit, entry: &BlocksEntry) -> Vec<([i32; 3], Lesson)> {
    let mut out: Vec<([i32; 3], Lesson)> = Vec::new();
    for p in &entry.pinned {
        let Some(l) = why(kit, entry, p.cell).ok().and_then(|w| w.lesson()) else {
            continue;
        };
        if !out
            .iter()
            .any(|(_, o)| o.on == l.on && o.near == l.near && o.place == l.place)
        {
            out.push((p.cell, l));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warehouse() -> SceneKit {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenes/3d/наборы/бетонный-склад.rkit");
        super::super::blocks_edit::parse_kit(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn stand_has_every_side_mix_once() {
        let s = all_sides();
        assert_eq!(s.len(), 16);
        assert_eq!(s[0], [false; 4]);
        assert_eq!(s[15], [true; 4]);
        let (grid, cases) = stand_grid(3);
        // 16 середин и по стороне на каждого соседа: 0·1 + 1·4 + 2·6 + 3·4 + 4·1 = 32.
        assert_eq!(grid.len(), 16 + 32);
        assert!(cases.iter().all(|(_, c)| grid.get(*c) == Some(3)));
        let rows = stand_rows(&grid, &['a', 'b', 'c', 'S']);
        assert_eq!(rows.len(), 15);
        // Середины первого ряда: без соседей, сосед сзади (он в строке выше), справа, спереди.
        assert_eq!(rows[1], " S   S   SS  S");
        let near = Case {
            sides: [true, false, false, true],
            cell: [0; 3],
            rules: vec![],
        }
        .near("стена");
        assert_eq!(near[0], ["*", "стена", "*"]);
        assert_eq!(near[1], ["стена", "@", "_"]);
        assert_eq!(near[2], ["*", "_", "*"]);
    }

    /// Склад: у стены все шестнадцать случаев закрыты правилами, у лестницы без
    /// соседей сверху — нет (лестница одной клеткой не бывает).
    #[test]
    fn warehouse_walls_cover_every_case() {
        let kit = warehouse();
        let rules = kit.rules().unwrap();
        let wall = rules.labels.iter().position(|l| l == "стена").unwrap() as u16;
        let c = cases(&rules, wall).unwrap();
        assert_eq!(c.len(), 16);
        assert!(c.iter().all(|c| !c.missing()), "{c:?}");
        let stair = rules.labels.iter().position(|l| l == "лестница").unwrap() as u16;
        let c = cases(&rules, stair).unwrap();
        assert!(c.iter().any(Case::missing), "{c:?}");
    }

    /// Кб.6: закрепили в углу склада опору — урок даёт правило, которое без закрепления
    /// ставит туда её же.
    #[test]
    fn lesson_from_a_pin_puts_the_same_piece_back() {
        let kit_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenes/3d/наборы/бетонный-склад.rkit");
        let kit_text = std::fs::read_to_string(kit_path).unwrap();
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/blocks.rspace"),
        )
        .unwrap();
        let cell = [0, 0, 0];
        let pinned =
            super::super::blocks_edit::set_pin(&text, 0, cell, Some(("опора", 90.0))).unwrap();
        let kit = super::super::blocks_edit::parse_kit(&kit_text).unwrap();
        let entry = super::super::blocks_edit::entries(&pinned).remove(0);
        let w = why(&kit, &entry, cell).unwrap();
        assert_eq!(w.pin, Some(("опора".to_owned(), 90.0)));
        assert!(
            w.placed.is_empty(),
            "закреплённую клетку правила не трогают"
        );
        let all = lessons(&kit, &entry);
        assert_eq!(all.len(), 1);
        let l = all[0].1.clone();
        assert_eq!(l.on, "стена");
        assert_eq!(l.near[0][0], "*");
        // Правило — в начало набора, закрепление снято.
        let (t, i) = super::super::kit_edit::add_rule_at(&kit_text, 0, &l.on).unwrap();
        let t = super::super::kit_edit::set_rule_field(
            &t,
            i,
            "near",
            &super::super::kit_edit::pattern_value(&l.near, true),
        )
        .unwrap();
        let t = super::super::kit_edit::set_rule_field(
            &t,
            i,
            "place",
            &super::super::kit_edit::place_value(&l.place),
        )
        .unwrap();
        let taught = super::super::blocks_edit::parse_kit(&t).unwrap();
        let free = super::super::blocks_edit::entries(&text).remove(0);
        let w = why(&taught, &free, cell).unwrap();
        assert_eq!(
            w.placed.first().map(|(r, p)| (*r, p.clone())),
            Some((0, vec!["опора".to_owned()]))
        );
        let rules = taught.rules().unwrap();
        let layout = rules
            .layout(&rules.grid(&free).unwrap(), free.seed, &[])
            .unwrap();
        let p = layout
            .placed
            .iter()
            .find(|p| p.cell == cell && p.rule == Some(0))
            .unwrap();
        assert_eq!(p.turn.rem_euclid(360.0), 90.0);
    }

    #[test]
    fn why_names_rules_and_neighbours() {
        let kit = warehouse();
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/blocks.rspace"),
        )
        .unwrap();
        let entry = super::super::blocks_edit::entries(&text).remove(0);
        // Угол склада: клетка 0·0·0 — стена, соседи справа и спереди тоже стены.
        let w = why(&kit, &entry, [0, 0, 0]).unwrap();
        assert_eq!(w.label.as_deref(), Some("стена"));
        assert_eq!(w.near[1][1], "@");
        assert_eq!(w.near[1][2], "стена");
        assert_eq!(w.below[1][1], reyvec_blocks::GROUND);
        assert!(!w.placed.is_empty() && !w.missing());
        let empty = why(&kit, &entry, [-5, 0, -5]).unwrap();
        assert!(empty.label.is_none() && !empty.missing());
    }

    /// Кб.7в: газон склада собран правилами по углам — у клетки газона нет правил
    /// клетки, но она не «без правила»: в её углах детали газона и бордюра.
    #[test]
    fn why_and_cases_know_corner_rules() {
        let kit = warehouse();
        let rules = kit.rules().unwrap();
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/blocks.rspace"),
        )
        .unwrap();
        let entry = super::super::blocks_edit::entries(&text).remove(0);
        let grid = rules.grid(&entry).unwrap();
        let lawn = rules.label_index("газон").unwrap();
        let cell = grid
            .cells()
            .into_iter()
            .find(|(_, l)| *l == lawn)
            .map(|(c, _)| c)
            .expect("клетка газона");
        let w = why(&kit, &entry, cell).unwrap();
        assert_eq!(w.label.as_deref(), Some("газон"));
        assert!(w.placed.is_empty(), "{:?}", w.placed);
        assert!(!w.corners.is_empty() && !w.missing(), "{w:?}");
        let pieces: Vec<&String> = w.corners.iter().flat_map(|(_, p)| p).collect();
        assert!(pieces.iter().any(|p| p.starts_with("газон-")), "{pieces:?}");
        assert!(w.corners.iter().all(|(r, _)| rules.corner_rule(*r)));
        // Стенд: все шестнадцать случаев газона закрыты правилами по углам.
        let c = cases(&rules, lawn).unwrap();
        assert!(c.iter().all(|c| !c.missing()), "{c:?}");
        assert!(
            c.iter()
                .all(|c| c.rules.iter().all(|r| rules.corner_rule(*r)))
        );
    }
}
