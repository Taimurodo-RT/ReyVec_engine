//! Земля сцены (10.6): сетка вещества из файла (`earth: [...]`) кусками 64 × 64 клетки.
//! Кусок — предмет с фигурами (заливка по веществам и кромка) и одной твёрдой составной
//! формой из выпуклых многоугольников: её видят и герой, и тела Rapier, и свет 2D.
//!
//! Копание (10.7): взрыв (Y) и `scene.dig` / `scene.fill` меняют клетки, на следующем
//! шаге логики перестраиваются только задетые куски. Твёрдое меняется сразу, а фигуры
//! режутся на треугольники здесь же (в потоке логики) и уходят в набор фигур через
//! почту ([`SceneWorld::take_shape_mail`] → [`SceneWorld::deliver_shapes`]): набор живёт
//! в потоке кадра. Пока новые фигуры не пришли, кусок рисуется старыми.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use super::*;
use reyvec_terrain::{ChunkShape, Earth2D, Matter};
use reyvec_vector::{PreparedShape, Tessellator};

/// Номера фигур в почте: общие для всех миров, чтобы фигура, нарезанная старым миром
/// (файл сцены сохранили), не досталась новому.
static TICKETS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Радиус воронки от взрыва, единицы сцены.
pub(super) const CRATER: f32 = 0.2;

/// Фигуры куска: заливки камня, земли, песка и кромка.
const ROLES: usize = 4;
const FILLS: [Matter; 3] = [Matter::Stone, Matter::Earth, Matter::Sand];

/// Как рисовать землю: из файла.
#[derive(Clone, Copy)]
pub(super) struct Look {
    depth: f64,
    shadow: bool,
    /// Цвета по ролям ([`FILLS`], потом кромка).
    colors: [Color; ROLES],
    edge_width: f64,
}

/// Фигура куска: предмет-фигура и её форма; `own` — форма нарезана во время игры (её
/// можно убрать из набора, когда кусок перестроится ещё раз).
#[derive(Clone, Copy)]
struct Drawn {
    entity: Entity,
    id: ShapeId,
    own: bool,
}

pub(super) struct Chunk {
    entity: Entity,
    shapes: [Option<Drawn>; ROLES],
    /// Порядок рисования фигур по ролям (выдан при сборке).
    orders: [u32; ROLES],
    /// Номер перестройки: пришедшие фигуры старой перестройки выбрасываются.
    generation: u32,
}

pub(super) struct EarthBody {
    pub(super) earth: Earth2D,
    look: Look,
    chunks: Vec<Chunk>,
}

/// Перестройка куска, фигуры которой ещё не пришли.
struct Waiting {
    generation: u32,
    need: usize,
    got: [Option<ShapeId>; ROLES],
}

/// Почта фигур: нарезанные фигуры (номер, фигура) для набора и ненужные формы.
#[derive(Default)]
pub struct ShapeMail {
    pub prepared: Vec<(u64, PreparedShape)>,
    pub drop: Vec<ShapeId>,
}

impl ShapeMail {
    /// Добавляет почту `other`.
    pub fn append(&mut self, mut other: ShapeMail) {
        self.prepared.append(&mut other.prepared);
        self.drop.append(&mut other.drop);
    }

    pub fn is_empty(&self) -> bool {
        self.prepared.is_empty() && self.drop.is_empty()
    }

    /// Кладёт нарезанное в набор и убирает ненужное; номера фигур — для
    /// [`SceneWorld::deliver_shapes`].
    pub fn post(self, library: &mut ShapeLibrary) -> Vec<(u64, ShapeId)> {
        for id in self.drop {
            library.remove(id);
        }
        self.prepared
            .into_iter()
            .map(|(ticket, p)| (ticket, library.insert(p)))
            .collect()
    }
}

/// Земля сцены: сетки и предметы их кусков.
#[derive(Resource, Default)]
pub(super) struct EarthRes {
    pub(super) list: Vec<EarthBody>,
    tess: Option<Tessellator>,
    /// Просьбы скриптов за шаг: где, радиус, чем заполнить.
    pub(super) requests: Vec<([f32; 2], f32, Matter)>,
    mail: ShapeMail,
    /// Номер фигуры в почте → земля, кусок, перестройка, роль.
    tickets: HashMap<u64, (usize, usize, u32, usize)>,
    waiting: HashMap<(usize, usize), Waiting>,
    /// Сколько кусков перестроено всего и время последней перестройки, мс.
    pub(super) rebuilt: usize,
    pub(super) rebuild_ms: f64,
}

impl EarthRes {
    pub(super) fn info(&self) -> Option<crate::EarthInfo> {
        if self.list.is_empty() {
            return None;
        }
        let mut info = crate::EarthInfo {
            rebuilt: self.rebuilt,
            rebuild_ms: self.rebuild_ms,
            ..Default::default()
        };
        for b in &self.list {
            info.cells += b.earth.size()[0] * b.earth.size()[1];
            info.chunks += b
                .chunks
                .iter()
                .filter(|c| c.shapes.iter().any(Option::is_some))
                .count();
        }
        Some(info)
    }
}

impl Spawner<'_> {
    /// Земля из файла: по предмету на кусок (у пустого куска нет фигур и твёрдого).
    pub(super) fn earth(&mut self, entries: &[crate::EarthEntry]) -> Result<(), SceneError> {
        let mut list = Vec::with_capacity(entries.len());
        for (k, e) in entries.iter().enumerate() {
            let name = if e.name.is_empty() {
                format!("земля {}", k + 1)
            } else {
                e.name.clone()
            };
            let fail = |m: String| SceneError::new(format!("{name}: {m}"));
            let mut earth = Earth2D::from_desc(&e.shape).map_err(fail)?;
            // Песок, которому не на чем лежать, ссыпается ещё до первого кадра.
            for _ in 0..4096 {
                if earth.step_sand() == 0 {
                    break;
                }
            }
            earth.take_dirty();
            let look = Look {
                depth: e.depth,
                shadow: e.shadow,
                colors: [e.stone.0, e.earth.0, e.sand.0, e.edge.0],
                edge_width: e.edge_width,
            };
            let [cx, cy] = earth.chunks();
            let mut chunks = Vec::with_capacity(cx * cy);
            for c in 0..cx * cy {
                let shape = earth.chunk_shape(c);
                chunks.push(self.earth_chunk(&look, &name, c, &shape).map_err(fail)?);
            }
            list.push(EarthBody {
                earth,
                look,
                chunks,
            });
        }
        let tess = Some(self.library.tessellator());
        self.world.insert_resource(EarthRes {
            list,
            tess,
            ..Default::default()
        });
        Ok(())
    }

    #[allow(clippy::needless_range_loop)]
    fn earth_chunk(
        &mut self,
        look: &Look,
        name: &str,
        c: usize,
        shape: &ChunkShape,
    ) -> Result<Chunk, String> {
        let me = self.spawn(
            (
                Name::new(format!("{name} · кусок {c}")),
                Placement {
                    depth: look.depth,
                    shadow: Some(look.shadow),
                    ..Placement::IDENTITY
                },
                GlobalPlacement::ROOT,
            ),
            None,
        );
        if let Some(solid) = solid_of(shape) {
            self.world.entity_mut(me).insert(solid);
        }
        let orders = std::array::from_fn(|_| self.next());
        let mut chunk = Chunk {
            entity: me,
            shapes: [None; ROLES],
            orders,
            generation: 0,
        };
        for role in 0..ROLES {
            let Some((key, path, stroke)) = role_path(look, shape, role) else {
                continue;
            };
            let id = crate::cached_white_shape(self.library, self.cache, key, path, stroke)?;
            let entity = spawn_shape(self.world, me, id, look.colors[role], orders[role]);
            chunk.shapes[role] = Some(Drawn {
                entity,
                id,
                own: false,
            });
        }
        Ok(chunk)
    }
}

/// Твёрдое куска: одна составная форма из выпуклых многоугольников заливки.
fn solid_of(shape: &ChunkShape) -> Option<Solid> {
    if shape.fill.is_empty() {
        return None;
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
    Some(solid)
}

type RolePath<'a> = (String, Box<dyn FnOnce() -> BezPath + 'a>, Option<f64>);

/// Контур роли `role` куска: ключ готовой формы, контур и толщина обводки. `None` —
/// этой роли в куске нет.
fn role_path<'a>(look: &Look, shape: &'a ChunkShape, role: usize) -> Option<RolePath<'a>> {
    if let Some(&matter) = FILLS.get(role) {
        let polys: Vec<&Vec<[f32; 2]>> = shape
            .fill
            .iter()
            .chain(&shape.overlay)
            .filter(|(m, _)| *m == matter)
            .map(|(_, p)| p)
            .collect();
        if polys.is_empty() {
            return None;
        }
        let key = format!("земля:{}", hash_lines(polys.iter().copied()));
        return Some((
            key,
            Box::new(move || path_of(polys.into_iter(), true)),
            None,
        ));
    }
    if look.edge_width <= 0.0 || shape.edges.is_empty() {
        return None;
    }
    let key = format!(
        "кромка:{}:{}",
        look.edge_width,
        hash_lines(shape.edges.iter())
    );
    Some((
        key,
        Box::new(move || path_of(shape.edges.iter(), false)),
        Some(look.edge_width),
    ))
}

use reyvec_vector::BezPath;

fn spawn_shape(world: &mut World, parent: Entity, id: ShapeId, tint: Color, order: u32) -> Entity {
    world
        .spawn((
            Placement::IDENTITY,
            GlobalPlacement::ROOT,
            VectorShape {
                id,
                tint,
                order,
                morph: None,
            },
            ChildOf(parent),
        ))
        .id()
}

/// Шаг земли: взрыв и просьбы скриптов копают, задетые куски перестраиваются.
pub(super) fn earth_step(world: &mut World) {
    let phys = world.resource::<PhysicsRes>();
    if phys.dt <= 0.0 {
        return;
    }
    let blast = phys.extra.blast_at();
    let mut res = world.resource_mut::<EarthRes>();
    if res.list.is_empty() {
        res.requests.clear();
        return;
    }
    let mut requests = std::mem::take(&mut res.requests);
    if let Some(at) = blast {
        requests.push(([at[0] as f32, at[1] as f32], CRATER, Matter::Empty));
    }
    let mut dirty = Vec::new();
    for (b, body) in res.list.iter_mut().enumerate() {
        for &(at, r, m) in &requests {
            body.earth.paint_circle(at, r, m);
        }
        body.earth.step_sand();
        dirty.extend(body.earth.take_dirty().into_iter().map(|c| (b, c)));
    }
    if dirty.is_empty() {
        return;
    }
    let started = std::time::Instant::now();
    for &(b, c) in &dirty {
        rebuild(world, b, c);
    }
    let areas: Vec<[f32; 4]> = {
        let res = world.resource::<EarthRes>();
        dirty
            .iter()
            .map(|&(b, c)| res.list[b].earth.chunk_rect(c))
            .collect()
    };
    for area in areas {
        water_walls(world, Some(area));
    }
    let mut res = world.resource_mut::<EarthRes>();
    res.rebuilt += dirty.len();
    res.rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
}

/// Стены воды клеток там, где земля: в прямоугольнике `area` или везде.
pub(super) fn water_walls(world: &mut World, area: Option<[f32; 4]>) {
    world.resource_scope::<super::water::WaterRes, _>(|world, mut water| {
        let earth = world.resource::<EarthRes>();
        if earth.list.is_empty() {
            return;
        }
        let solid = |at: [f32; 2]| {
            earth.list.iter().any(|b| {
                b.earth
                    .cell_at(at)
                    .is_some_and(|(i, j)| b.earth.solid(i, j))
            })
        };
        water.earth_walls(area, &solid);
    });
}

/// Перестройка куска: твёрдое сразу, фигуры — нарезать и отправить почтой.
fn rebuild(world: &mut World, b: usize, c: usize) {
    let mut res = world.resource_mut::<EarthRes>();
    let res = &mut *res;
    let body = &mut res.list[b];
    let shape = body.earth.chunk_shape(c);
    let look = body.look;
    let chunk = &mut body.chunks[c];
    chunk.generation += 1;
    let (entity, generation) = (chunk.entity, chunk.generation);
    let mut waiting = Waiting {
        generation,
        need: 0,
        got: [None; ROLES],
    };
    for role in 0..ROLES {
        let Some((_, path, stroke)) = role_path(&look, &shape, role) else {
            continue;
        };
        let Some(tess) = res.tess else { continue };
        let prepared = match tess.prepare(
            crate::white_shape(path(), stroke),
            reyvec_vector::FillMethod::Triangles,
        ) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!("земля: кусок {c} не разбит на треугольники: {e}");
                continue;
            }
        };
        let ticket = TICKETS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        res.tickets.insert(ticket, (b, c, generation, role));
        res.mail.prepared.push((ticket, prepared));
        waiting.need += 1;
    }
    let done = waiting.need == 0;
    res.waiting.insert((b, c), waiting);
    match solid_of(&shape) {
        Some(solid) => {
            world.entity_mut(entity).insert(solid);
        }
        None => {
            world.entity_mut(entity).remove::<Solid>();
        }
    }
    if done {
        // Кусок выкопан до пустоты: фигур нет, убрать старые можно сразу.
        apply(world, b, c);
    }
}

/// Все фигуры перестройки пришли: старые фигуры куска меняются на новые.
fn apply(world: &mut World, b: usize, c: usize) {
    let mut res = world.resource_mut::<EarthRes>();
    let Some(w) = res.waiting.remove(&(b, c)) else {
        return;
    };
    let body = &res.list[b];
    let look = body.look;
    let chunk = &body.chunks[c];
    let (parent, orders, old) = (chunk.entity, chunk.orders, chunk.shapes);
    let mut dropped = Vec::new();
    let mut shapes = [None; ROLES];
    let mut despawn = Vec::new();
    for role in 0..ROLES {
        if let Some(d) = old[role]
            && d.own
        {
            dropped.push(d.id);
        }
        match (old[role], w.got[role]) {
            (Some(d), Some(id)) => {
                shapes[role] = Some(Drawn {
                    entity: d.entity,
                    id,
                    own: true,
                });
            }
            (Some(d), None) => despawn.push(d.entity),
            (None, Some(id)) => {
                shapes[role] = Some(Drawn {
                    entity: Entity::PLACEHOLDER,
                    id,
                    own: true,
                });
            }
            (None, None) => {}
        }
    }
    res.mail.drop.extend(dropped);
    for e in despawn {
        world.despawn(e);
    }
    for role in 0..ROLES {
        let Some(d) = &mut shapes[role] else { continue };
        if d.entity == Entity::PLACEHOLDER {
            d.entity = spawn_shape(world, parent, d.id, look.colors[role], orders[role]);
        } else if let Some(mut v) = world.get_mut::<VectorShape>(d.entity) {
            v.id = d.id;
        }
    }
    world.resource_mut::<EarthRes>().list[b].chunks[c].shapes = shapes;
}

impl SceneWorld {
    /// Вещество земли в точке сцены (10.6): `None` — за пределами всех сеток.
    pub fn earth_at(&self, at: [f32; 2]) -> Option<Matter> {
        self.world.resource::<EarthRes>().list.iter().find_map(|b| {
            let (i, j) = b.earth.cell_at(at)?;
            Some(b.earth.get(i, j))
        })
    }

    /// Выкопать (`Matter::Empty`) или заполнить круг земли; куски перестроятся на
    /// следующем шаге логики.
    pub fn dig(&mut self, at: [f32; 2], r: f32, matter: Matter) {
        self.world
            .resource_mut::<EarthRes>()
            .requests
            .push((at, r, matter));
    }

    /// Земля для панели (как в снимке).
    pub fn earth_info(&self) -> Option<crate::EarthInfo> {
        self.world.resource::<EarthRes>().info()
    }

    /// Почта фигур для набора (в потоке кадра: [`ShapeMail::post`]).
    pub fn take_shape_mail(&mut self) -> ShapeMail {
        std::mem::take(&mut self.world.resource_mut::<EarthRes>().mail)
    }

    /// Номера фигур, положенных в набор из почты: куски меняют фигуры на новые.
    pub fn deliver_shapes(&mut self, delivered: &[(u64, ShapeId)]) {
        let mut ready = Vec::new();
        {
            let mut res = self.world.resource_mut::<EarthRes>();
            let res = &mut *res;
            for &(ticket, id) in delivered {
                let Some((b, c, generation, role)) = res.tickets.remove(&ticket) else {
                    res.mail.drop.push(id);
                    continue;
                };
                match res.waiting.get_mut(&(b, c)) {
                    Some(w) if w.generation == generation => {
                        w.got[role] = Some(id);
                        w.need -= 1;
                        if w.need == 0 {
                            ready.push((b, c));
                        }
                    }
                    // Кусок успели перестроить ещё раз: эта фигура уже не нужна.
                    _ => res.mail.drop.push(id),
                }
            }
        }
        for (b, c) in ready {
            apply(&mut self.world, b, c);
        }
    }

    /// Мир больше не нужен: почта и все формы, нарезанные во время игры.
    pub fn take_all_shape_mail(&mut self) -> ShapeMail {
        let mut mail = self.take_shape_mail();
        let res = self.world.resource::<EarthRes>();
        for body in &res.list {
            for chunk in &body.chunks {
                mail.drop.extend(
                    chunk
                        .shapes
                        .iter()
                        .flatten()
                        .filter(|d| d.own)
                        .map(|d| d.id),
                );
            }
        }
        mail
    }

    /// Почта фигур сразу в набор (без потока логики: проверки, сценарии).
    pub fn exchange_shapes(&mut self, library: &mut ShapeLibrary) {
        let mail = self.take_shape_mail();
        if mail.is_empty() {
            return;
        }
        let delivered = mail.post(library);
        self.deliver_shapes(&delivered);
    }
}

/// Ломаные — в контур; `closed` — замкнутые многоугольники.
fn path_of<'a>(lines: impl Iterator<Item = &'a Vec<[f32; 2]>>, closed: bool) -> BezPath {
    let mut path = BezPath::new();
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
