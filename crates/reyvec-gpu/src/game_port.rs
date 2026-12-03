//! Розетка для игры (шаг Д.3в, `docs/engine-modules.md`): то, что графике нужно от мира
//! игры, — и ничего больше.
//!
//! Игрой владеет хозяин (`reyvec-app`): он собирает её из мира (`reyvec-scene`) и
//! передаёт графике ссылкой в кадр и в те вызовы, которым она нужна. Графика не знает,
//! как мир устроен внутри: она получает снимок [`Scene`] (договор `reyvec-frame`), места
//! тел сцены «3D» ([`SpaceMotion`]) и просит загрузить файл сцены, потому что новые
//! формы мира ложатся в её набор фигур ([`ShapeLibrary`]).

use std::path::Path;
use std::sync::Arc;

use reyvec_frame::{Accepted, PlayScript, PlayStep, Scene, SceneLoadTime};
use reyvec_sdf::{SpaceMotion, SpaceScene};
use reyvec_terrain::TerrainEdit;
use reyvec_vector::ShapeLibrary;

/// Игра глазами графики: 2D-сцена «из файла» и сцена «3D».
pub trait GamePort {
    /// Пример 2D-сцены, когда своего файла нет: текст и папка, от которой считать пути.
    fn example_file(&self) -> (&'static str, &'static Path);
    /// Сценарий нажатий для кадров без окна (герой встаёт в `start`, мир шагает в кадре).
    fn set_play(&mut self, script: PlayScript);
    /// Новый текст файла 2D-сцены (правка того же файла). `None` — мир ещё грузится в
    /// фоне или файл не принят (ошибку хозяин видит у игры).
    fn set_file(
        &mut self,
        text: &str,
        dir: Option<&Path>,
        library: &mut ShapeLibrary,
    ) -> Option<Accepted>;
    /// Другой файл 2D-сцены: состояние прежнего мира не переносится.
    fn switch_file(
        &mut self,
        text: &str,
        dir: Option<&Path>,
        library: &mut ShapeLibrary,
    ) -> Option<Accepted>;
    /// Окно: файл сцены режется в потоке загрузки, логика шагает в своём потоке.
    fn use_threads(&mut self, library: &ShapeLibrary);
    /// Готовый мир из потока загрузки, если он пришёл.
    fn poll(&mut self, library: &mut ShapeLibrary) -> Option<Accepted>;
    /// Мир сцены ещё грузится.
    fn loading(&self) -> bool;
    /// Чем кончилась последняя загрузка в фоне (строка «Загрузка» на панели).
    fn last_load(&self) -> Option<SceneLoadTime>;
    /// Мир к моменту `time` (секунды сцены). По сценарию без окна — шаги логики кадра.
    fn update(&mut self, time: f32, library: &mut ShapeLibrary) -> Vec<PlayStep>;
    /// Последний снимок 2D-мира.
    fn scene(&self) -> Arc<Scene>;
    /// Идёт сценарий без окна (частицы шагают по шагам логики).
    fn playing(&self) -> bool;

    /// Новая сцена «3D» прочиталась: игра принимает её (физика заново) или нет —
    /// тогда рисуется прежняя.
    fn space_accept(&mut self, space: &SpaceScene) -> bool;
    /// Файл сцены «3D» не прочёлся.
    fn space_reject(&mut self, error: String);
    /// Время сцены «3D» `time`: места тел, правки земли и вода к кадру. `None` — в
    /// сцене нет физики, она рисуется как в файле.
    fn space_motion(&mut self, time: f32) -> Option<SpaceMotion>;
    /// Мир столкновений есть (сцене без тел он строится по запросу).
    fn space_ensure(&mut self, space: &SpaceScene, time: Option<f32>) -> Result<(), String>;
    /// Взрыв: сколько тел задело; `None` — физики нет.
    fn space_blast(&mut self, at: [f32; 3], radius: f32, speed: f32) -> Option<usize>;
    /// Правка земли в мире игры (графика правит свою копию сама).
    fn space_edit_terrain(&mut self, edit: TerrainEdit);
    /// Ходит ли человечек.
    fn space_walking(&self) -> bool;
    /// Человечек встаёт там, где глаза `eye`.
    fn space_start_walk(&mut self, eye: [f32; 3]);
    /// Человечек уходит, камера снова летает.
    fn space_stop_walk(&mut self);
    /// Нажать кнопку на луче взгляда: имя кнопки.
    fn space_press(&mut self, eye: [f32; 3], dir: [f32; 3]) -> Option<String>;
    /// Где глаза человечка на время `time`; `None` — не ходим.
    fn space_walker_eye(&self, time: f32) -> Option<[f32; 3]>;
}
