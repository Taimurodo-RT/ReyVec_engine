//! Сетки блоков уровня, которые можно менять во время игры (Кб.8).
//!
//! Сетка помнит свой набор, правила и замысел (метки по клеткам) и умеет разложить
//! детали заново. `scene.place` / `scene.remove` в скрипте меняют метку одной клетки;
//! раскладка всей сетки пересчитывается, поэтому соседние детали (стыки стен, перила,
//! бордюр) перестраиваются сами. Поток физики и рисование держат по своей копии и
//! делают одну и ту же правку: физика — у себя (твёрдые коробки), рисование — у себя
//! (детали-предметы в конце списка сцены).

use std::path::{Path, PathBuf};

use glam::Vec3;
use reyvec_blocks::{BlocksEntry, Grid, Kit, Pin, Rules};
use reyvec_sdf::Shape3;

use crate::block_solids::{self, Solid};
use crate::space_file::{MaterialEntry, NO_RULE, ObjectEntry, sample_object};

/// Одна сетка блоков с готовой раскладкой.
#[derive(Clone, Debug)]
pub struct BlockGrid {
    kit: Kit<Shape3, MaterialEntry>,
    rules: Rules,
    grid: Grid,
    at: [f32; 3],
    seed: u64,
    pinned: Vec<Pin>,
    /// Детали — предметы сцены (призраки: физика видит `solids`), и красные кубы клеток
    /// без правила.
    pub objects: Vec<ObjectEntry>,
    /// Твёрдые тела: слитые коробки и то, что на коробки не раскладывается.
    pub solids: Vec<Solid>,
}

impl BlockGrid {
    /// Читает набор сетки (путь — от папки сцены `dir`) и раскладывает детали.
    /// `label` — как назвать сетку в ошибке.
    pub fn load(
        entry: &BlocksEntry,
        dir: Option<&Path>,
        label: &str,
    ) -> Result<(Self, PathBuf), String> {
        let path = match dir {
            Some(d) => d.join(&entry.kit),
            None => PathBuf::from(&entry.kit),
        };
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{label}: {e}"))?;
        let kit: Kit<Shape3, MaterialEntry> = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(&text)
            .map_err(|e| format!("{label}: {e}"))?;
        let rules = kit.rules().map_err(|e| format!("{label}: {e}"))?;
        let grid = rules.grid(entry).map_err(|e| format!("{label}: {e}"))?;
        let mut g = Self {
            kit,
            rules,
            grid,
            at: entry.at,
            seed: entry.seed,
            pinned: entry.pinned.clone(),
            objects: Vec::new(),
            solids: Vec::new(),
        };
        g.lay().map_err(|e| format!("{label}: {e}"))?;
        Ok((g, path))
    }

    /// Раскрывает ссылки на модели (`Use`) в формах деталей набора и раскладывает
    /// детали заново.
    pub fn resolve(
        &mut self,
        mut f: impl FnMut(&mut Shape3) -> Result<(), String>,
    ) -> Result<(), String> {
        for p in &mut self.kit.pieces {
            f(&mut p.shape).map_err(|e| format!("деталь «{}»: {e}", p.name))?;
            if let Some(s) = &mut p.solid {
                f(s).map_err(|e| format!("деталь «{}»: {e}", p.name))?;
            }
        }
        self.lay()
    }

    /// Материалы набора (их дописывают в материалы сцены, если таких имён нет).
    pub fn materials(&self) -> &[MaterialEntry] {
        &self.kit.materials
    }

    /// Раскладывает детали по замыслу заново: `objects` и `solids`.
    fn lay(&mut self) -> Result<(), String> {
        let layout = self.rules.layout(&self.grid, self.seed, &self.pinned)?;
        let sample = sample_object()?;
        let origin = Vec3::from(self.at);
        let kit = &self.kit;
        self.objects.clear();
        self.solids.clear();
        // Физика (Кб.2): детали, что раскладываются на коробки вдоль осей, сливаются;
        // остальные (пандус лестницы) идут как есть.
        let mut boxes: Vec<(Vec3, Vec3)> = Vec::new();
        for p in &layout.placed {
            let piece = &kit.pieces[p.piece];
            let at = origin + Vec3::from(p.at);
            let turn = [0.0, p.turn, 0.0];
            // Правило-ряд (Кб.7б): деталь на весь ряд клеток.
            let long = |s: &Shape3| block_solids::stretch(s, kit.cell[0], p.length);
            let shape = long(&piece.shape);
            let solid = long(piece.solid.as_ref().unwrap_or(&piece.shape));
            if !block_solids::boxes(&solid, at, turn, &mut boxes) {
                self.solids.push(Solid {
                    at: at.to_array(),
                    turn,
                    shape: solid,
                });
            }
            let mut o = sample.clone();
            o.ghost = true;
            o.name = format!(
                "блоки: {} {}·{}·{}",
                piece.name, p.cell[0], p.cell[1], p.cell[2]
            );
            o.material.clone_from(&piece.material);
            o.at = at.to_array();
            o.turn = turn;
            o.shape = shape;
            self.objects.push(o);
        }
        self.solids.extend(
            block_solids::merge(boxes)
                .into_iter()
                .map(|(lo, hi)| Solid::aabb(lo, hi)),
        );
        let [cx, cy, cz] = self.rules.cell;
        for c in &layout.missing {
            let mut o = sample.clone();
            o.name = format!("блоки: нет правила {}·{}·{}", c[0], c[1], c[2]);
            o.material = NO_RULE.into();
            o.at = (origin
                + Vec3::new(
                    (c[0] as f32 + 0.5) * cx,
                    c[1] as f32 * cy + 0.35 * cx.min(cz),
                    (c[2] as f32 + 0.5) * cz,
                ))
            .to_array();
            let side = 0.6 * cx.min(cz);
            o.shape = Shape3::Box {
                size: [side; 3],
                round: 0.04 * side,
            };
            self.objects.push(o);
        }
        Ok(())
    }

    /// Клетка сетки, в которой лежит точка мира `p`.
    pub fn cell_at(&self, p: [f32; 3]) -> [i32; 3] {
        let [cx, cy, cz] = self.rules.cell;
        [
            ((p[0] - self.at[0]) / cx).floor() as i32,
            ((p[1] - self.at[1]) / cy + 1e-3).floor() as i32,
            ((p[2] - self.at[2]) / cz).floor() as i32,
        ]
    }

    /// Метка клетки `cell` (имя) или `None`.
    pub fn label(&self, cell: [i32; 3]) -> Option<&str> {
        self.grid
            .get(cell)
            .and_then(|l| self.rules.labels.get(l as usize))
            .map(String::as_str)
    }

    /// Рядом ли клетка с сеткой (внутри её рамки или на шаг за ней).
    fn near(&self, cell: [i32; 3]) -> bool {
        self.grid.cells().iter().any(|(c, _)| {
            (c[0] - cell[0]).abs() <= 1
                && (c[1] - cell[1]).abs() <= 1
                && (c[2] - cell[2]).abs() <= 1
        })
    }

    /// Ставит метку `word` (имя или буква; `None` — убрать) в клетку `cell` и
    /// раскладывает детали заново. `Ok(false)` — в клетке уже это.
    pub fn set(&mut self, cell: [i32; 3], word: Option<&str>) -> Result<bool, String> {
        let label = match word {
            Some(w) => Some(
                self.rules
                    .label_index(w)
                    .ok_or_else(|| format!("в наборе нет метки «{w}»"))?,
            ),
            None => None,
        };
        if self.grid.get(cell) == label {
            return Ok(false);
        }
        let before = self.grid.get(cell);
        self.grid.set(cell, label);
        if let Err(e) = self.lay() {
            self.grid.set(cell, before);
            self.lay()?;
            return Err(e);
        }
        Ok(true)
    }
}

/// Правка сетки блоков из скрипта: точка мира и метка (`None` — убрать).
#[derive(Clone, Debug, PartialEq)]
pub struct BlockEdit {
    pub at: [f32; 3],
    pub label: Option<String>,
}

/// Все сетки блоков уровня, которые можно менять во время игры.
#[derive(Clone, Debug, Default)]
pub struct BlockWorld {
    pub grids: Vec<BlockGrid>,
}

impl BlockWorld {
    /// Делает правку `edit`. Ответ — номер изменённой сетки (`None` — ничего не
    /// поменялось). Ставить — в сетку, рядом с которой клетка (первая такая, иначе
    /// первая сетка); убирать — из сетки, где в клетке метка.
    pub fn apply(&mut self, edit: &BlockEdit) -> Result<Option<usize>, String> {
        let pick = match &edit.label {
            Some(_) => self
                .grids
                .iter()
                .position(|g| g.near(g.cell_at(edit.at)))
                .or_else(|| (!self.grids.is_empty()).then_some(0)),
            None => self
                .grids
                .iter()
                .position(|g| g.label(g.cell_at(edit.at)).is_some()),
        };
        let Some(k) = pick else {
            return Ok(None);
        };
        let g = &mut self.grids[k];
        let cell = g.cell_at(edit.at);
        Ok(g.set(cell, edit.label.as_deref())?.then_some(k))
    }

    /// Твёрдые тела всех сеток по порядку.
    pub fn solids(&self) -> impl Iterator<Item = &Solid> {
        self.grids.iter().flat_map(|g| &g.solids)
    }

    /// Предметы всех сеток по порядку.
    pub fn objects(&self) -> impl Iterator<Item = &ObjectEntry> {
        self.grids.iter().flat_map(|g| &g.objects)
    }

    /// Сколько всего предметов в сетках.
    pub fn object_count(&self) -> usize {
        self.grids.iter().map(|g| g.objects.len()).sum()
    }

    /// Есть ли сетки.
    pub fn is_empty(&self) -> bool {
        self.grids.is_empty()
    }
}

/// Сетки равны, если раскладка одна: те же предметы и твёрдые тела.
impl PartialEq for BlockGrid {
    fn eq(&self, other: &Self) -> bool {
        self.objects == other.objects && self.solids == other.solids && self.grid == other.grid
    }
}

impl PartialEq for BlockWorld {
    fn eq(&self, other: &Self) -> bool {
        self.grids == other.grids
    }
}
