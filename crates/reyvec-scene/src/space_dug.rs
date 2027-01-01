//! Земля столкновений из объёмного поля копаемой земли (Тр.3в): вместо карты высот с
//! вырезами мир столкновений берёт сетки кусков поля (`reyvec_space::terrain_mesh`), а
//! после ямы или насыпи перестраивает только задетые куски. Тела рядом просыпаются
//! (так делает сам мир при замене неподвижной части).
//!
//! Кто держит поле и когда его правит — решает сцена; здесь только мир столкновений.

use reyvec_game::physics3d::Shape3D;
use reyvec_sdf::chunk_mesh::{ChunkKey, ChunkSettings};
use reyvec_space::terrain_mesh::{chunks_near, collision_chunk, dirty_chunks};
use reyvec_terrain::{Box3, TerrainVolume};

use super::SpacePhysics;

/// Номер неподвижной части мира для куска поля: старший бит — «кусок поля», дальше по
/// 20 бит на ось (со сдвигом, чтобы влезли отрицательные). Номера кусков карты высот
/// маленькие и с этими не встречаются.
fn dug_key(key: ChunkKey) -> usize {
    let part = |v: i32| ((v + (1 << 19)) as usize) & 0xF_FFFF;
    (1usize << 62) | (part(key.at.x) << 40) | (part(key.at.y) << 20) | part(key.at.z)
}

impl SpacePhysics {
    /// Перевести землю столкновений на поле `volume`: куски карты высот убираются,
    /// встают сетки кусков поля по всей земле (её коробка по карте высот, с запасом в
    /// кусок вниз и вверх). Ответ — сколько кусков встало. Земли нет — ничего.
    pub fn set_dug_ground(
        &mut self,
        volume: &TerrainVolume,
        settings: &ChunkSettings,
    ) -> Result<usize, String> {
        let Some(map) = self.terrain.as_ref() else {
            return Ok(0);
        };
        let [ox, oz] = map.origin();
        let [sx, sz] = map.size();
        let [y0, y1] = map.range();
        let pad = settings.size_at(0);
        let lo = glam::Vec3::new(ox, y0 - pad, oz);
        let hi = glam::Vec3::new(ox + sx, y1 + pad, oz + sz);
        for key in std::mem::take(&mut self.ground_keys) {
            self.world
                .set_ground_parts(key, &[], [0.0; 3])
                .map_err(|e| format!("земля, кусок {key}: {e}"))?;
            self.fixed = self.fixed.saturating_sub(1);
        }
        self.rebuild_dug(volume, settings, &chunks_near(lo, hi, settings))
    }

    /// После правки поля с коробкой изменений `changed` — перестроить задетые куски.
    /// Ответ — сколько кусков с сеткой получилось среди перестроенных.
    pub fn update_dug_ground(
        &mut self,
        volume: &TerrainVolume,
        settings: &ChunkSettings,
        changed: Box3,
    ) -> Result<usize, String> {
        let keys: Vec<ChunkKey> = dirty_chunks(changed, settings)
            .into_iter()
            .filter(|k| k.lod == 0)
            .collect();
        self.rebuild_dug(volume, settings, &keys)
    }

    fn rebuild_dug(
        &mut self,
        volume: &TerrainVolume,
        settings: &ChunkSettings,
        keys: &[ChunkKey],
    ) -> Result<usize, String> {
        let mut built = 0;
        for &key in keys {
            let parts: Vec<Shape3D> = collision_chunk(volume, key, settings)
                .map(|(vertices, triangles)| Shape3D::Mesh {
                    vertices,
                    triangles,
                })
                .into_iter()
                .collect();
            built += parts.len();
            self.world
                .set_ground_parts(dug_key(key), &parts, [0.0; 3])
                .map_err(|e| format!("копаемая земля, кусок {key:?}: {e}"))?;
        }
        Ok(built)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    use reyvec_space::SpaceScene;
    use reyvec_space::terrain_mesh::terrain_chunking;

    fn run(p: &mut SpacePhysics, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            p.advance(1.0 / 60.0);
        }
    }

    /// Шар над ямой в поле проваливается в неё, шар в стороне лежит на земле.
    #[test]
    fn balls_fall_into_a_dug_hole() {
        let s = SpaceScene::parse(
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "м", color: (0.5, 0.5, 0.5))],
                terrain: (
                    land: (chunks: (1, 1), step: 0.25, shape: Flat(height: 0.0)),
                    layers: [(material: "м")],
                ),
                objects: [
                    (name: "над ямой", material: "м", at: (2.0, 1.5, 2.0),
                        shape: Sphere(radius: 0.25), body: (density: 1000.0)),
                    (name: "в стороне", material: "м", at: (-6.0, 1.5, 2.0),
                        shape: Sphere(radius: 0.25), body: (density: 1000.0)),
                ])"#,
        )
        .unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        let map = Arc::new(s.terrain().expect("в сцене земля").clone());
        let mut volume = TerrainVolume::from_height(map, 0.25);
        let settings = terrain_chunking(&volume);
        let built = p.set_dug_ground(&volume, &settings).unwrap();
        assert!(built > 0, "куски земли встали");
        let changed = volume.dig([2.0, 0.0, 2.0], 1.2).unwrap();
        assert!(p.update_dug_ground(&volume, &settings, changed).unwrap() > 0);
        run(&mut p, 3.0);
        let places = p.places();
        let hole = places.iter().find(|q| q.object == 0).unwrap();
        let side = places.iter().find(|q| q.object == 1).unwrap();
        assert!(hole.at[1] < -0.3, "шар не упал в яму: {hole:?}");
        assert!(
            (side.at[1] - 0.25).abs() < 0.1,
            "шар в стороне не на земле: {side:?}"
        );
    }
}
