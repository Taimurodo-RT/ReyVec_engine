//! Земля треугольниками (Тр.3б-2): куски сетки земли, которые строит мир
//! (`reyvec_space::terrain_chunks`), рисует проход «полигоны 3D» вместе с сетками форм.
//!
//! Мир отдаёт куски простыми данными ([`TerrainPieces`]): места вершин, нормали, номера
//! материалов сцены, тройки номеров. Куски лежат в буфере сеток из форм после самих
//! сеток форм (`sync_shape_buffer`), места у них — без сдвига. Земля лучами при этом
//! остаётся в буфере сцены: по ней считаются тени, вода и почвы, а луч глаза землю
//! пропускает (слово `TERRAIN_NO_EYE` раздела земли, `terrain.slang`) — её пиксели дают
//! треугольники.

use super::*;
use reyvec_space::terrain_chunks::{TerrainMesh, TerrainPieces};

impl Demo {
    /// Земля треугольниками (Тр.3б): включена ли.
    pub fn terrain_triangles(&self) -> bool {
        self.space3d.terrain_triangles
    }

    /// Включает и выключает землю треугольниками со следующего кадра: мир начинает или
    /// перестаёт строить куски.
    pub fn set_terrain_triangles(&mut self, on: bool) {
        self.space3d.terrain_triangles = on;
        if !on {
            self.space3d.terrain_pieces = None;
        }
    }

    /// Куски земли из кадра мира (`SpaceDraw::terrain_pieces`). Пока первый набор
    /// строится, рисуется земля лучами.
    pub(super) fn take_terrain_pieces(&mut self, pieces: Option<std::sync::Arc<TerrainPieces>>) {
        self.space3d.terrain_pieces = if self.space3d.terrain_triangles {
            pieces
        } else {
            None
        };
    }

    /// Набор кусков, который сейчас рисуется (если землю рисуют треугольники).
    pub(super) fn terrain_drawn(&self) -> Option<&std::sync::Arc<TerrainPieces>> {
        self.space3d
            .terrain_pieces
            .as_ref()
            .filter(|t| self.space3d.terrain_triangles && !t.pieces.is_empty())
    }

    /// Места кусков земли для прохода «полигоны 3D»: номер сетки в буфере и место без
    /// сдвига. Пусто — буфер собран не для этого набора (или землю рисуют лучи).
    pub(super) fn terrain_places(&self) -> Vec<(usize, reyvec_sdf::shape_mesh::Rigid)> {
        let (Some(buffer), Some(t)) = (self.space3d.shape_buffer.as_ref(), self.terrain_drawn())
        else {
            return Vec::new();
        };
        if buffer.source.1 != Some(t.generation) {
            return Vec::new();
        }
        (0..t.pieces.len())
            .map(|i| {
                (
                    buffer.shape_count + i,
                    reyvec_sdf::shape_mesh::Rigid::IDENTITY,
                )
            })
            .collect()
    }
}

/// Кусок земли как сетка формы для буфера сеток (`space::shape_mesh_words`). Материал
/// у всех вершин — [`crate::space::TERRAIN_MESH_MATERIAL`]: шейдер берёт материал земли
/// в точке пикселя (`mesh_point` в `march.slang`), как земля лучами. Материалы вершин
/// сменялись бы посреди треугольника — границы слоёв выходили зубчатыми.
pub(super) fn piece_mesh(mesh: &TerrainMesh) -> std::sync::Arc<reyvec_sdf::shape_mesh::ShapeMesh> {
    std::sync::Arc::new(reyvec_sdf::shape_mesh::ShapeMesh {
        positions: mesh.positions.clone(),
        normals: mesh.normals.clone(),
        materials: vec![crate::space::TERRAIN_MESH_MATERIAL; mesh.positions.len()],
        indices: mesh.indices.clone(),
        cell: 0.0,
    })
}
