//! Земля движка (этап 10): земля 2D ([`Earth2D`]) — сетка вещества (земля, камень,
//! песок, пусто) с клеткой в несколько сантиметров, гладкий край по клеткам (marching
//! squares), куски 64 × 64 клетки, которые перестраиваются только после правки; карта
//! высот 3D ([`HeightMap`], 10.13) — высоты кусками 128 × 128 точек с материалами по
//! наклону и высоте. Плитки (10.24) лягут сюда же.

// Ар.7: загрузчики и форматы файлов не падают на чужом файле — ошибка называет файл и
// что не так. `unwrap` вне тестов запрещён; там, где значение есть всегда, — `expect`
// с причиной.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

mod cut;
mod earth2d;
mod edit;
mod erosion;
mod height;
mod noise;
mod rays;
mod sea;
mod volume;

pub use cut::{Cut, MAX_CUTS, cuts_distance};
pub use earth2d::{CHUNK, ChunkShape, Earth2D, EarthDesc, Matter, NoiseDesc};
pub use edit::{Brush, TerrainEdit};
pub use erosion::{ErosionDesc, ErosionStats, erode};
pub use height::{HeightDesc, HeightMap, HeightShape, LayerRule, POINTS, TerrainPart};
pub use rays::{FLOW_WORD, TerrainHit, TerrainRays};
pub use sea::{BLUR_PER_METER, FillDesc, FlowDesc, Sea, SeaDesc, SpringDesc};
pub use volume::{BRICK, BaseField, Box3, TerrainVolume};
