//! Копаемая земля треугольниками (Тр.3): объёмное поле земли
//! ([`reyvec_terrain::TerrainVolume`]) превращается в сетку тем же сборщиком кусками, что
//! и формы ([`reyvec_sdf::chunk_mesh`]). Земля и формы друг о друге не знают; здесь,
//! в сцене, поле земли подаётся сборщику как [`Field3`].
//!
//! Узлы куска самого мелкого уровня совпадают с узлами поля (шаг куска — шаг поля), и
//! сетка берёт значения узлов как есть. После правки ([`TerrainVolume::dig`],
//! [`TerrainVolume::fill`]) пересобираются только куски, которые задевает её коробка
//! ([`dirty_chunks`]); остальные сетки остаются прежними до бита.

use glam::Vec3;
use reyvec_sdf::chunk_mesh::{ChunkKey, ChunkSettings, chunks_in_box, mesh_chunk_skirted};
use reyvec_sdf::shape_mesh::{Field3, ShapeMesh};
use reyvec_terrain::{Box3, TerrainVolume};

/// Поле земли для сборщика сеток.
#[derive(Clone, Copy, Debug)]
pub struct VolumeField<'a>(pub &'a TerrainVolume);

impl Field3 for VolumeField<'_> {
    fn distance(&self, p: Vec3) -> (f32, u32) {
        let (d, m) = self.0.distance(p.to_array());
        (d, m as u32)
    }
}

/// Как резать землю на куски: клетка самого мелкого уровня — шаг поля, 32 клетки в
/// куске, четыре уровня, упрощение до десятой доли клетки.
pub fn terrain_chunking(volume: &TerrainVolume) -> ChunkSettings {
    ChunkSettings {
        cells: 32,
        cell: volume.cell(),
        refine: 9.0,
        levels: 4,
        max_error: volume.cell() * 0.1,
    }
}

/// Сетка куска земли `key` (нахлёст на гранях `skirts`, как у форм).
pub fn mesh_terrain_chunk(
    volume: &TerrainVolume,
    key: ChunkKey,
    settings: &ChunkSettings,
    skirts: u8,
) -> Option<ShapeMesh> {
    mesh_chunk_skirted(&VolumeField(volume), key, settings, skirts)
}

/// Куски всех уровней, которые задевает правка с коробкой `changed`: их сетки надо
/// пересобрать. Кусок берёт клетку запаса с каждой стороны, поэтому коробка расширяется
/// на две клетки своего уровня.
pub fn dirty_chunks(changed: Box3, settings: &ChunkSettings) -> Vec<ChunkKey> {
    let (lo, hi) = (Vec3::from(changed.0), Vec3::from(changed.1));
    (0..settings.levels.max(1))
        .flat_map(|lod| {
            let pad = Vec3::splat(2.0 * settings.cell_at(lod));
            chunks_in_box(lo - pad, hi + pad, lod, settings)
        })
        .collect()
}

/// Сетка для физики: вершины в мире и тройки номеров.
pub type CollisionMesh = (Vec<[f32; 3]>, Vec<[u32; 3]>);

/// Сетка столкновений куска земли самого мелкого уровня (Тр.3в): вершины в мире (без
/// копий на острых рёбрах — физике нормали не нужны) и тройки номеров; `None` — куска
/// поверхность не касается. Нахлёста нет: у физики все куски одного уровня, стыки точные.
pub fn collision_chunk(
    volume: &TerrainVolume,
    key: ChunkKey,
    settings: &ChunkSettings,
) -> Option<CollisionMesh> {
    let mesh = mesh_terrain_chunk(volume, key, settings, 0)?;
    let mut index: std::collections::HashMap<[u32; 3], u32> = std::collections::HashMap::new();
    let mut vertices = Vec::new();
    let mut new_of = Vec::with_capacity(mesh.positions.len());
    for p in &mesh.positions {
        let k = p.to_array().map(f32::to_bits);
        let i = *index.entry(k).or_insert_with(|| {
            vertices.push(p.to_array());
            (vertices.len() - 1) as u32
        });
        new_of.push(i);
    }
    let triangles: Vec<[u32; 3]> = mesh
        .indices
        .chunks_exact(3)
        .map(|t| [0, 1, 2].map(|k| new_of[t[k] as usize]))
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .collect();
    (!triangles.is_empty()).then_some((vertices, triangles))
}

/// Куски самого мелкого уровня, которые задевает коробка `lo..hi` (для физики).
pub fn chunks_near(lo: Vec3, hi: Vec3, settings: &ChunkSettings) -> Vec<ChunkKey> {
    chunks_in_box(lo, hi, 0, settings)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;

    /// Ровная земля с пологим склоном и бугром: кривая поверхность, как у настоящей.
    fn ground() -> TerrainVolume {
        TerrainVolume::new(
            0.1,
            Arc::new(|p: [f32; 3]| {
                let h = 0.05 * p[0] + 0.3 * (-(p[0] * p[0] + p[2] * p[2]) / 8.0).exp();
                ((p[1] - h) * 0.95, 1)
            }),
        )
    }

    fn mesh_all(volume: &TerrainVolume, keys: &[ChunkKey]) -> HashMap<ChunkKey, ShapeMesh> {
        let s = terrain_chunking(volume);
        keys.iter()
            .filter_map(|&k| mesh_terrain_chunk(volume, k, &s, 0).map(|m| (k, m)))
            .collect()
    }

    #[test]
    fn digging_rebuilds_only_touched_chunks() {
        let mut volume = ground();
        let s = terrain_chunking(&volume);
        let region = (Vec3::new(-4.0, -2.0, -4.0), Vec3::new(4.0, 2.0, 4.0));
        let keys = chunks_in_box(region.0, region.1, 0, &s);
        let before = mesh_all(&volume, &keys);
        assert!(!before.is_empty());
        let changed = volume.dig([0.4, 0.2, -0.3], 0.8).expect("яма меняет поле");
        let dirty = dirty_chunks(changed, &s);
        let after = mesh_all(&volume, &keys);
        let mut rebuilt = 0;
        for key in &keys {
            let (a, b) = (before.get(key), after.get(key));
            if dirty.contains(key) {
                rebuilt += 1;
                continue;
            }
            assert!(a == b, "кусок {key:?} не задет правкой, но сетка другая");
        }
        // Яма у начала координат задевает куски 2 × 2 × 2 вокруг него, не больше.
        assert!(
            (1..=8).contains(&rebuilt),
            "пересобрано {rebuilt} из {}",
            keys.len()
        );
        // В яме есть поверхность ниже прежней земли.
        let deep = after
            .values()
            .flat_map(|m| &m.positions)
            .any(|p| p.y < -0.4 && p.x.abs() < 1.0 && p.z.abs() < 1.0);
        assert!(deep, "стенки и дно ямы в сетке");
    }

    #[test]
    fn dug_ground_is_closed_inside_the_region() {
        // Сетка ямы вместе с землёй вокруг замкнута везде, кроме краёв области.
        let mut volume = ground();
        volume.dig([0.0, 0.1, 0.0], 0.7);
        volume.fill([1.6, 0.4, 0.5], 0.5, 3);
        let s = terrain_chunking(&volume);
        let keys = chunks_in_box(Vec3::splat(-3.2), Vec3::splat(3.2), 0, &s);
        let meshes = mesh_all(&volume, &keys);
        let key = |p: Vec3| p.to_array().map(f32::to_bits);
        let mut edges: HashMap<([u32; 3], [u32; 3]), (i32, Vec3)> = HashMap::new();
        for m in meshes.values() {
            for t in m.indices.chunks_exact(3) {
                for k in 0..3 {
                    let (a, b) = (
                        m.positions[t[k] as usize],
                        m.positions[t[(k + 1) % 3] as usize],
                    );
                    let (ka, kb) = (key(a), key(b));
                    if ka == kb {
                        continue;
                    }
                    let e = edges.entry((ka.min(kb), ka.max(kb))).or_insert((0, a));
                    e.0 += if ka < kb { 1 } else { -1 };
                }
            }
        }
        let open_inside = edges
            .values()
            .filter(|(v, p)| *v != 0 && p.x.abs() < 2.5 && p.z.abs() < 2.5)
            .count();
        assert_eq!(open_inside, 0, "дыры в сетке земли внутри области");
        let materials: std::collections::BTreeSet<u32> = meshes
            .values()
            .flat_map(|m| m.materials.iter().copied())
            .collect();
        assert!(materials.contains(&3), "насыпь со своим материалом");
    }
}
