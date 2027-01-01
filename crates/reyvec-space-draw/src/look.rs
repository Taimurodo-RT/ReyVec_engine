//! Что мир отдаёт графике к кадру сцены «3D» (Ар.5в, Ар.5д): откуда графика смотрит
//! ([`StageView`]), общее на всю сцену ([`SpaceLook`]) и кадр ([`SpaceDraw`]).

use std::sync::Arc;

use glam::{Mat3, Vec3};
use reyvec_sdf::shape3d::Material3;

use crate::effects::SceneEffect;
use crate::frame::{CameraEntry, ModelTop, SpaceFrame, WorldScreen};

impl SpaceLook {
    /// Направление на солнце: из неба сцены или прежнее общее.
    pub fn sun(&self) -> Vec3 {
        self.sky.as_ref().map_or(crate::view3d::SUN, |s| s.sun)
    }
}

/// Откуда рисование смотрит на сцену в этом кадре: это графика говорит миру до кадра.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageView {
    /// Глаз камеры без тряски: тряску (`scene.shake`) мир прибавляет сам ([`shake_offset`]).
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    /// То, что в руке (И.7г): насколько достано и поднесено к лицу, от 0 до 1.
    pub lift: f32,
    pub face: f32,
    /// Ширина кадра, делённая на высоту.
    pub aspect: f32,
    /// Время кадра для тряски (у тряски своё время — время окна, не сцены).
    pub clock: f32,
    /// Трясти ли камеру (только в сцене «3D» без листа).
    pub shake: bool,
    /// Тени плоскостей (переключатель панели).
    pub plane_shadows: bool,
    /// Модели собираются в кадре треугольниками, как до С.9е (сравнение).
    pub models_per_frame: bool,
    /// Значки над моделями (И.9б): только у моделей с именем с этого начала. `None` — не
    /// нужны.
    pub marks: Option<&'static str>,
    /// Нужна ли земля треугольниками (Тр.3б): куски сетки земли для взгляда
    /// ([`SpaceDraw::terrain_pieces`]). Без этого они не строятся.
    pub terrain_triangles: bool,
}

/// Сдвиг глаза тряской камеры (С.6в): размах `shake` метров по осям камеры.
pub fn shake_offset(right: Vec3, up: Vec3, clock: f32, shake: f32) -> Vec3 {
    (right * (clock * 71.0).sin() + up * (clock * 53.0 + 1.3).cos()) * shake
}

/// Общее на всю сцену для рисования: меняется, только когда сцена принята заново или
/// скрипт переложил блоки, поставил след.
#[derive(Clone, Debug, Default)]
pub struct SpaceLook {
    /// Камера из файла (если записана): по её правке графика ставит камеру заново.
    pub camera: Option<CameraEntry>,
    /// Камера, с которой сцена открывается.
    pub home_camera: reyvec_sdf::Camera3D,
    pub compute: bool,
    pub haze: f32,
    /// Небо и солнце (Кр.2); `None` — прежний вид.
    pub sky: Option<reyvec_sdf::sky::Sky>,
    pub culling_off: bool,
    pub view_culling_off: bool,
    pub materials: Vec<Material3>,
    pub textures: Vec<Arc<reyvec_sdf::model3d::ModelTexture>>,
    pub bricks: Vec<reyvec_sdf::brick3d::BrickRef>,
    pub screens: Vec<WorldScreen>,
    pub effects: Vec<SceneEffect>,
    pub moving_count: usize,
    pub object_count: usize,
    /// Шарики ламп, которые светятся и тени не бросают (идут последними среди форм).
    pub bulbs: usize,
    pub has_held_screen: bool,
    /// Формы кадра в начале сцены: для сеток режима «треугольники» (8.20а).
    pub mesh_shapes: Vec<reyvec_sdf::shape3d::Shape3>,
    /// Какие формы только лучами: меняются во времени сами (8.20е), сетка у них одна на
    /// всю сцену не годится. По одному на форму.
    pub rays_only: Vec<bool>,
    /// Чем форму просит рисовать её предмет (Тр.4): `None` — как решит движок,
    /// `Some(true)` — треугольниками, `Some(false)` — лучами. По одному на форму.
    pub draw_wishes: Vec<Option<bool>>,
    /// Файлы, которые сцена прочла (модели, эффекты): за ними следит хозяин.
    pub model_files: Vec<std::path::PathBuf>,
    /// Окна с интерьером (ФИ.2в) и их готовые снимки.
    pub interiors: Vec<reyvec_interior::draw::InteriorDraw>,
}

/// Где предмет, за которым едет эффект, и его поворот (нет — эффект стоит сам).
pub type FxPose = Option<(Vec3, Mat3)>;

/// Сцена «3D» к кадру: что рисовать (`SpaceStage::draw` в `reyvec-space`).
#[derive(Clone, Debug, Default)]
pub struct SpaceDraw {
    pub look: Arc<SpaceLook>,
    /// Номер принятой сцены: новый — графика сбрасывает то, что строила для прежней.
    pub loaded: u64,
    /// Время сцены кадра.
    pub time: f32,
    pub frame: SpaceFrame,
    /// По одному на [`SpaceLook::effects`]: где предмет эффекта и спрятан ли он.
    pub fx_poses: Vec<FxPose>,
    pub fx_hidden: Vec<bool>,
    /// Формы предметов, которых в кадре нет (спрятаны скриптом), по номерам форм файла.
    pub gone: Vec<bool>,
    /// Тряска камеры сейчас, м (графика сдвигает глаз тем же [`shake_offset`]).
    pub shake: f32,
    /// Модели и середины их верха для значков (если просили [`StageView::marks`]).
    pub tops: Vec<ModelTop>,
    /// Земля треугольниками (Тр.3б, если просили [`StageView::terrain_triangles`]): набор
    /// кусков сетки для взгляда. `None` — не просили, земли нет или первый набор ещё
    /// строится.
    pub terrain_pieces: Option<Arc<crate::terrain::TerrainPieces>>,
}
