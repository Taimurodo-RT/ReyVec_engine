use super::*;
use reyvec_terrain::{Brush, HeightDesc};

/// Ровная земля 64 × 64 м на высоте 1.3 м, шаг 1 м.
fn flat() -> HeightMap {
    let d: HeightDesc =
        ron::from_str("(chunks: (1, 1), step: 1.0, shape: Flat(height: 1.3))").unwrap();
    HeightMap::new(&d, Vec::new()).unwrap()
}

/// Куски для проверок: мельче и с более ранним огрублением, чтобы на маленькой земле
/// были разные уровни и постройка шла быстро в отладочной сборке.
fn chunker(map: &HeightMap) -> TerrainChunker {
    let volume = TerrainVolume::from_height(Arc::new(map.clone()), map.step());
    let settings = ChunkSettings {
        cells: 16,
        refine: 1.5,
        levels: 3,
        ..terrain_chunking(&volume)
    };
    TerrainChunker::with_settings(volume, settings, map)
}

#[test]
fn pieces_cover_the_land_finer_near_the_eye() {
    let map = flat();
    let mut chunks = chunker(&map);
    let eye = Vec3::new(5.0, 3.0, 5.0);
    let out = chunks.update_blocking(eye).expect("набор достроен");
    assert!(!out.pieces.is_empty());
    assert!(out.triangles > 0);
    for p in &out.pieces {
        for v in &p.mesh.positions {
            assert!((v.y - 1.3).abs() < 0.05, "вершина {v} не на земле");
        }
    }
    // У глаза — самые мелкие куски, а есть и крупнее.
    let lods: HashSet<u8> = out.pieces.iter().map(|p| p.lod).collect();
    assert!(lods.contains(&0) && lods.len() > 1, "уровни {lods:?}");
    // Тот же глаз — тот же набор, без новой постройки.
    let again = chunks.update(eye, None).unwrap();
    assert!(Arc::ptr_eq(&out, &again));
}

#[test]
fn digging_rebuilds_only_touched_pieces() {
    let mut map = flat();
    let mut chunks = chunker(&map);
    let eye = Vec3::new(5.0, 3.0, 5.0);
    let before = chunks.update_blocking(eye).unwrap();
    let edit = TerrainEdit::Brush {
        brush: Brush::Dig,
        at: [4.0, 1.3, 4.0],
        radius: 1.5,
        strength: 1.0,
    };
    assert!(map.apply(&edit) > 0);
    map.take_dirty();
    chunks.edit(&edit, &map);
    let after = chunks.update_blocking(eye).unwrap();
    assert!(after.generation > before.generation);
    // Яма видна в сетке.
    let deep = after
        .pieces
        .iter()
        .flat_map(|p| &p.mesh.positions)
        .any(|v| v.y < 0.5 && (v.x - 4.0).abs() < 1.5 && (v.z - 4.0).abs() < 1.5);
    assert!(deep, "дно ямы в сетке");
    // Куски вдали от ямы — те же сетки, не перестроенные.
    let old: HashMap<([i32; 3], u8), &Arc<TerrainMesh>> = before
        .pieces
        .iter()
        .map(|p| ((p.at, p.lod), &p.mesh))
        .collect();
    let mut same = 0;
    let mut rebuilt = 0;
    for p in &after.pieces {
        match old.get(&(p.at, p.lod)) {
            Some(m) if Arc::ptr_eq(m, &p.mesh) => same += 1,
            _ => rebuilt += 1,
        }
    }
    assert!(same > 0 && rebuilt > 0, "те же {same}, новые {rebuilt}");
    assert!(
        rebuilt < after.pieces.len() / 2,
        "перестроено слишком много: {rebuilt}"
    );
}

#[test]
fn old_pieces_stay_until_new_ones_are_built() {
    let mut map = flat();
    let mut chunks = chunker(&map);
    let eye = Vec3::new(5.0, 3.0, 5.0);
    let before = chunks.update_blocking(eye).unwrap();
    let edit = TerrainEdit::Brush {
        brush: Brush::Dig,
        at: [4.0, 1.3, 4.0],
        radius: 1.5,
        strength: 1.0,
    };
    map.apply(&edit);
    map.take_dirty();
    chunks.edit(&edit, &map);
    // Сразу после правки постройка только заказана: в кадре прежний набор целиком.
    let now = chunks.update(eye, None).unwrap();
    assert!(Arc::ptr_eq(&now, &before));
}
