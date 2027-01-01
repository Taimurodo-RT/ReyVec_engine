//! Земля треугольниками в кадре (Тр.3б): куски сетки земли сцены для взгляда из глаза.
//!
//! Земля сцены — карта высот с вырезами ([`reyvec_terrain::HeightMap`]). Здесь она
//! становится объёмным полем ([`TerrainVolume::from_height`]) и режется на куски сборщиком
//! форм ([`reyvec_sdf::chunk_mesh`]): рядом с глазом куски мелкие, вдали крупные
//! ([`chunks_for_view`]), на стыке уровней — нахлёст ([`coarser_faces`]). Сетки строятся в
//! фоне, на всех ядрах; кадр берёт готовый набор. Пока новый набор не достроен, в кадре
//! остаётся прежний целиком: дыр на месте недостроенных кусков не бывает.
//!
//! После правки земли ([`TerrainChunker::edit`]) пересобираются только задетые куски, а
//! прежние их сетки рисуются до тех пор, пока не будут готовы новые.
//!
//! Графике земля отдаётся простыми данными ([`TerrainPieces`]: место куска, уровень и
//! сетка [`TerrainMesh`] из чисел), без типов земли и сборщика: графика от
//! `reyvec-terrain` не зависит, а кадр 3D потом переезжает в данные для рисования.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc;

use glam::{IVec3, Vec3};
use reyvec_sdf::chunk_mesh::{ChunkKey, ChunkSettings, chunks_for_view, coarser_faces};
use reyvec_sdf::shape_mesh::ShapeMesh;
use reyvec_terrain::{HeightMap, TerrainEdit, TerrainRays, TerrainVolume};

use crate::terrain_mesh::{dirty_chunks, mesh_terrain_chunk, terrain_chunking};

/// Сетка куска земли в координатах мира: вершины, единичные нормали наружу, номер
/// материала сцены у каждой вершины и тройки номеров вершин (обход против часовой
/// стрелки снаружи).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerrainMesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub materials: Vec<u32>,
    pub indices: Vec<u32>,
}

impl TerrainMesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

impl From<ShapeMesh> for TerrainMesh {
    fn from(m: ShapeMesh) -> Self {
        Self {
            positions: m.positions,
            normals: m.normals,
            materials: m.materials,
            indices: m.indices,
        }
    }
}

/// Кусок земли для рисования.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainPiece {
    /// Место куска на решётке его уровня (в кусках).
    pub at: [i32; 3],
    /// Уровень подробности: 0 — самый мелкий, каждый следующий вдвое крупнее.
    pub lod: u8,
    /// Сетка в координатах мира.
    pub mesh: Arc<TerrainMesh>,
}

/// Набор кусков земли для кадра. Новый набор — новый `generation`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerrainPieces {
    pub pieces: Vec<TerrainPiece>,
    pub generation: u64,
    /// Треугольников во всех кусках.
    pub triangles: usize,
}

/// Кусок с маской нахлёста на гранях.
type Job = (ChunkKey, u8);
type Built = Vec<(Job, Option<Arc<TerrainMesh>>)>;

/// Куски земли сцены: строит и держит сетки, отдаёт набор для взгляда.
pub struct TerrainChunker {
    volume: Arc<TerrainVolume>,
    /// Раздел земли для лучей: по нему вершины берут материал сцены, как у земли лучами
    /// (слой, крутизна, стенки вырезов). `None` — у вершин номер слоя.
    rays: Option<Arc<TerrainRays>>,
    settings: ChunkSettings,
    /// Коробка земли: куски только внутри неё.
    bounds: (Vec3, Vec3),
    /// Готовые сетки (пустой кусок — `None`).
    cache: HashMap<Job, Option<Arc<TerrainMesh>>>,
    /// Растёт с каждой правкой: сетки фоновой постройки по прежней земле не берутся.
    version: u64,
    busy: Option<(u64, mpsc::Receiver<Built>)>,
    /// Клетка глаза, для которой выбраны куски, и выбранные куски.
    eye_cell: Option<IVec3>,
    wanted: Vec<Job>,
    /// Что сейчас в наборе кадра: куски и версия земли.
    shown: Option<(Vec<Job>, u64)>,
    out: Option<Arc<TerrainPieces>>,
    generation: u64,
}

impl TerrainChunker {
    /// Куски для земли `map`. Шаг поля — шаг карты высот.
    pub fn new(map: &HeightMap) -> Self {
        let volume = TerrainVolume::from_height(Arc::new(map.clone()), map.step());
        let settings = terrain_chunking(&volume);
        Self::with_settings(volume, settings, map)
    }

    fn with_settings(volume: TerrainVolume, settings: ChunkSettings, map: &HeightMap) -> Self {
        Self {
            bounds: land_box(map, &settings),
            volume: Arc::new(volume),
            rays: None,
            settings,
            cache: HashMap::new(),
            version: 0,
            busy: None,
            eye_cell: None,
            wanted: Vec::new(),
            shown: None,
            out: None,
            generation: 0,
        }
    }

    /// Как земля режется на куски.
    pub fn settings(&self) -> &ChunkSettings {
        &self.settings
    }

    /// Земля поменялась правкой `edit`; `map` — карта уже после правки. Задетые куски
    /// пересобираются, до готовности в кадре их прежние сетки.
    pub fn edit(&mut self, edit: &TerrainEdit, map: &HeightMap) {
        let volume = TerrainVolume::from_height(Arc::new(map.clone()), map.step());
        self.volume = Arc::new(volume);
        self.bounds = land_box(map, &self.settings);
        let (lo, hi) = edit_box(edit, self.bounds, self.settings.cell);
        let dirty: HashSet<ChunkKey> = dirty_chunks((lo.to_array(), hi.to_array()), &self.settings)
            .into_iter()
            .collect();
        self.cache.retain(|(key, _), _| !dirty.contains(key));
        self.version += 1;
    }

    /// Набор кусков для глаза `eye`: забирает готовое из фона, заказывает недостающее.
    /// `rays` — раздел земли этого кадра (материалы вершин). `None` — ещё ни один набор
    /// не достроен.
    pub fn update(
        &mut self,
        eye: Vec3,
        rays: Option<&Arc<TerrainRays>>,
    ) -> Option<Arc<TerrainPieces>> {
        self.rays = rays.cloned();
        self.take_built();
        // Куски выбираются заново, когда глаз ушёл на четверть мелкого куска.
        let step = self.settings.size_at(0) * 0.25;
        let cell = (eye / step).floor().as_ivec3();
        if self.eye_cell != Some(cell) {
            self.eye_cell = Some(cell);
            let keys = chunks_for_view(self.bounds.0, self.bounds.1, eye, &self.settings);
            let faces = coarser_faces(&keys);
            self.wanted = keys
                .into_iter()
                .map(|k| (k, faces.get(&k).copied().unwrap_or(0)))
                .collect();
        }
        let missing: Vec<Job> = self
            .wanted
            .iter()
            .filter(|j| !self.cache.contains_key(j))
            .copied()
            .collect();
        if missing.is_empty() {
            self.publish();
        } else if self.busy.is_none() {
            self.start(missing);
        }
        self.out.clone()
    }

    /// Ждёт, пока набор для глаза `eye` не будет достроен (для проверок и снимков).
    pub fn update_blocking(&mut self, eye: Vec3) -> Option<Arc<TerrainPieces>> {
        loop {
            let rays = self.rays.clone();
            let out = self.update(eye, rays.as_ref());
            if self.busy.is_none() && self.shown.as_ref().is_some_and(|s| s.1 == self.version) {
                return out;
            }
            if let Some((_, rx)) = &self.busy
                && let Ok(built) = rx.recv()
            {
                let version = self.busy.take().map_or(0, |b| b.0);
                self.keep(version, built);
            }
        }
    }

    fn take_built(&mut self) {
        let Some((version, rx)) = &self.busy else {
            return;
        };
        match rx.try_recv() {
            Ok(built) => {
                let version = *version;
                self.busy = None;
                self.keep(version, built);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                tracing::warn!("Земля треугольниками: постройка кусков упала");
                self.busy = None;
            }
        }
    }

    fn keep(&mut self, version: u64, built: Built) {
        // Построено по прежней земле: задетые правкой куски уже выброшены из запаса и
        // будут заказаны снова, незадетые прежними и остались.
        if version != self.version {
            return;
        }
        self.cache.extend(built);
    }

    fn start(&mut self, jobs: Vec<Job>) {
        let volume = self.volume.clone();
        let rays = self.rays.clone();
        let settings = self.settings;
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("земля кусками".into())
            .spawn(move || {
                let _ = tx.send(build(&volume, rays.as_deref(), &settings, &jobs));
            });
        match spawned {
            Ok(_) => self.busy = Some((self.version, rx)),
            Err(e) => tracing::warn!("Земля треугольниками: поток не запустился: {e}"),
        }
    }

    fn publish(&mut self) {
        if self
            .shown
            .as_ref()
            .is_some_and(|(jobs, v)| *v == self.version && *jobs == self.wanted)
        {
            return;
        }
        let pieces: Vec<TerrainPiece> = self
            .wanted
            .iter()
            .filter_map(|j| {
                let mesh = self.cache.get(j)?.clone()?;
                Some(TerrainPiece {
                    at: j.0.at.to_array(),
                    lod: j.0.lod,
                    mesh,
                })
            })
            .collect();
        self.generation += 1;
        let triangles = pieces.iter().map(|p| p.mesh.triangle_count()).sum();
        self.out = Some(Arc::new(TerrainPieces {
            pieces,
            generation: self.generation,
            triangles,
        }));
        self.shown = Some((self.wanted.clone(), self.version));
        // Запас не растёт без конца: вдали от глаза лишние сетки забываются.
        if self.cache.len() > 4 * self.wanted.len().max(64) {
            let keep: HashSet<Job> = self.wanted.iter().copied().collect();
            self.cache.retain(|j, _| keep.contains(j));
        }
    }
}

/// Сетки кусков `jobs` на всех ядрах.
fn build(
    volume: &TerrainVolume,
    rays: Option<&TerrainRays>,
    settings: &ChunkSettings,
    jobs: &[Job],
) -> Built {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(jobs.len())
        .max(1);
    let per = jobs.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let parts: Vec<_> = jobs
            .chunks(per.max(1))
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|&(key, skirts)| {
                            let mesh = mesh_terrain_chunk(volume, key, settings, skirts)
                                .filter(|m| !m.indices.is_empty())
                                .map(|mut m| {
                                    if let Some(rays) = rays {
                                        scene_materials(&mut m, rays);
                                    }
                                    Arc::new(TerrainMesh::from(m))
                                });
                            ((key, skirts), mesh)
                        })
                        .collect::<Built>()
                })
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|p| p.join().unwrap_or_default())
            .collect()
    })
}

/// Материалы вершин — материалы сцены, как у земли лучами в той же точке.
fn scene_materials(mesh: &mut ShapeMesh, rays: &TerrainRays) {
    for ((m, p), n) in mesh
        .materials
        .iter_mut()
        .zip(&mesh.positions)
        .zip(&mesh.normals)
    {
        *m = rays.material_at(p.to_array(), n.to_array());
    }
}

/// Коробка земли: по карте, по высоте от низа вырезов до верха карты, с запасом в две
/// клетки.
fn land_box(map: &HeightMap, settings: &ChunkSettings) -> (Vec3, Vec3) {
    let [x, z] = map.origin();
    let [w, d] = map.size();
    let [low, high] = map.range();
    let low = map
        .cuts()
        .iter()
        .map(|c| c.bounds().0[1])
        .fold(low, f32::min);
    let pad = 2.0 * settings.cell;
    (
        Vec3::new(x, low - pad, z),
        Vec3::new(x + w, high + pad, z + d),
    )
}

/// Где правка могла поменять землю: по x и z — круг правки с запасом, по высоте — вся
/// земля (кисть меняет столбик целиком).
fn edit_box(edit: &TerrainEdit, land: (Vec3, Vec3), cell: f32) -> (Vec3, Vec3) {
    let column = |x: f32, z: f32, r: f32| {
        let r = r + cell;
        (
            Vec3::new(x - r, land.0.y, z - r),
            Vec3::new(x + r, land.1.y, z + r),
        )
    };
    match edit {
        TerrainEdit::Brush { at, radius, .. } => column(at[0], at[2], *radius),
        // Вал воронки доходит до полутора радиусов.
        TerrainEdit::Crater { at, radius, .. } => column(at[0], at[1], radius * 1.5),
        TerrainEdit::Cut(c) => {
            let (lo, hi) = c.bounds();
            (
                Vec3::from(lo) - Vec3::splat(cell),
                Vec3::from(hi) + Vec3::splat(cell),
            )
        }
    }
}

#[cfg(test)]
#[path = "terrain_chunks_tests.rs"]
mod tests;
