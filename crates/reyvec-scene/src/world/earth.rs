//! Земля сцены (10.6): сетка вещества из файла (`earth: [...]`) кусками 64 × 64 клетки.
//! Кусок — предмет с фигурами (заливка по веществам и кромка) и одной твёрдой составной
//! формой из выпуклых многоугольников: её видят и герой, и тела Rapier, и свет 2D.

use std::hash::{Hash, Hasher};

use super::*;
use reyvec_terrain::{ChunkShape, Earth2D, Matter};

/// Земля сцены: сетки и предметы их кусков (перестройка после копания — 10.7).
#[derive(Resource, Default)]
pub(super) struct EarthRes {
    pub(super) list: Vec<EarthBody>,
}

pub(super) struct EarthBody {
    pub(super) earth: Earth2D,
    /// Предмет куска по номеру куска (`None` — кусок пустой).
    pub(super) chunks: Vec<Option<Entity>>,
}

impl Spawner<'_> {
    /// Земля из файла: по предмету на непустой кусок.
    pub(super) fn earth(&mut self, entries: &[crate::EarthEntry]) -> Result<(), SceneError> {
        let mut list = Vec::with_capacity(entries.len());
        for (k, e) in entries.iter().enumerate() {
            let name = if e.name.is_empty() {
                format!("земля {}", k + 1)
            } else {
                e.name.clone()
            };
            let fail = |m: String| SceneError::new(format!("{name}: {m}"));
            let earth = Earth2D::from_desc(&e.shape).map_err(fail)?;
            let [cx, cy] = earth.chunks();
            let mut chunks = Vec::with_capacity(cx * cy);
            for c in 0..cx * cy {
                let shape = earth.chunk_shape(c);
                chunks.push(self.earth_chunk(e, &name, c, &shape).map_err(fail)?);
            }
            list.push(EarthBody { earth, chunks });
        }
        self.world.insert_resource(EarthRes { list });
        Ok(())
    }

    fn earth_chunk(
        &mut self,
        e: &crate::EarthEntry,
        name: &str,
        c: usize,
        shape: &ChunkShape,
    ) -> Result<Option<Entity>, String> {
        if shape.fill.is_empty() {
            return Ok(None);
        }
        let pieces: Vec<reyvec_game::Form> = shape
            .fill
            .iter()
            .map(|(_, p)| reyvec_game::Form::Fill {
                loops: vec![
                    p.iter()
                        .map(|q| [f64::from(q[0]), f64::from(q[1])])
                        .collect(),
                ],
            })
            .collect();
        let mut solid = Solid::rect([0.0, 0.0], false, 0.0);
        solid.form = Some(Arc::new(reyvec_game::Form::Parts(pieces)));
        let me = self.spawn(
            (
                Name::new(format!("{name} · кусок {c}")),
                Placement {
                    depth: e.depth,
                    shadow: Some(e.shadow),
                    ..Placement::IDENTITY
                },
                GlobalPlacement::ROOT,
                solid,
            ),
            None,
        );
        for (matter, color) in [
            (Matter::Stone, e.stone),
            (Matter::Earth, e.earth),
            (Matter::Sand, e.sand),
        ] {
            let polys: Vec<&Vec<[f32; 2]>> = shape
                .fill
                .iter()
                .filter(|(m, _)| *m == matter)
                .map(|(_, p)| p)
                .collect();
            if polys.is_empty() {
                continue;
            }
            let key = format!("земля:{}", hash_lines(polys.iter().copied()));
            let id = crate::cached_white_shape(
                self.library,
                self.cache,
                key,
                || path_of(polys.iter().copied(), true),
                None,
            )?;
            self.earth_shape(me, id, color.0);
        }
        if e.edge_width > 0.0 && !shape.edges.is_empty() {
            let key = format!("кромка:{}:{}", e.edge_width, hash_lines(shape.edges.iter()));
            let id = crate::cached_white_shape(
                self.library,
                self.cache,
                key,
                || path_of(shape.edges.iter(), false),
                Some(e.edge_width),
            )?;
            self.earth_shape(me, id, e.edge.0);
        }
        Ok(Some(me))
    }

    fn earth_shape(&mut self, parent: Entity, id: ShapeId, tint: Color) {
        let order = self.next();
        self.spawn(
            (
                Placement::IDENTITY,
                GlobalPlacement::ROOT,
                VectorShape {
                    id,
                    tint,
                    order,
                    morph: None,
                },
            ),
            Some(parent),
        );
    }
}

impl SceneWorld {
    /// Вещество земли в точке сцены (10.6): `None` — за пределами всех сеток.
    pub fn earth_at(&self, at: [f32; 2]) -> Option<Matter> {
        self.world.resource::<EarthRes>().list.iter().find_map(|b| {
            let (i, j) = b.earth.cell_at(at)?;
            Some(b.earth.get(i, j))
        })
    }

    /// Земля для панели: клеток и непустых кусков.
    pub fn earth_stats(&self) -> (usize, usize) {
        let res = self.world.resource::<EarthRes>();
        let cells = res
            .list
            .iter()
            .map(|b| b.earth.size()[0] * b.earth.size()[1]);
        let chunks = res.list.iter().map(|b| b.chunks.iter().flatten().count());
        (cells.sum(), chunks.sum())
    }
}

/// Ломаные — в контур; `closed` — замкнутые многоугольники.
fn path_of<'a>(
    lines: impl Iterator<Item = &'a Vec<[f32; 2]>>,
    closed: bool,
) -> reyvec_vector::BezPath {
    let mut path = reyvec_vector::BezPath::new();
    for l in lines {
        for (k, p) in l.iter().enumerate() {
            let p = (f64::from(p[0]), f64::from(p[1]));
            if k == 0 {
                path.move_to(p);
            } else {
                path.line_to(p);
            }
        }
        if closed {
            path.close_path();
        }
    }
    path
}

/// Отпечаток ломаных для ключа готовой формы.
fn hash_lines<'a>(lines: impl Iterator<Item = &'a Vec<[f32; 2]>>) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for l in lines {
        l.len().hash(&mut h);
        for p in l {
            p[0].to_bits().hash(&mut h);
            p[1].to_bits().hash(&mut h);
        }
    }
    h.finish()
}
