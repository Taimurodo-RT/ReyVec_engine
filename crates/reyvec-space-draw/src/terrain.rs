//! Земля треугольниками для рисования (Тр.3б): куски сетки простыми данными.

use std::sync::Arc;

use glam::Vec3;
use reyvec_sdf::shape_mesh::ShapeMesh;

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
