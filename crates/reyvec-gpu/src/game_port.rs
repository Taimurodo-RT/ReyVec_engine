//! Розетка для игры (шаг Д.3в, `docs/engine-modules.md`): то, что графике нужно от мира
//! игры, — и ничего больше.
//!
//! Игрой владеет хозяин (`reyvec-app`): он собирает её из мира (`reyvec-scene`). Кадр
//! графика игру не зовёт (шаг Д.7г): перед кадром она говорит, что ей нужно
//! ([`WorldAsk`]), хозяин спрашивает игру ([`GamePort::world`]) и отдаёт готовое в кадр
//! ([`WorldFeed`]: снимок [`Scene`], шаги логики, места тел сцены «3D»). Игру графика
//! видит только в командах программы: загрузить файл сцены (новые формы мира ложатся в
//! её набор фигур [`ShapeLibrary`]), взрыв, человечек, кнопка.

use std::path::Path;
use std::sync::Arc;

use reyvec_frame::{Accepted, PlayScript, PlayStep, Scene, SceneLoadTime};
use reyvec_sdf::{SpaceMotion, SpaceScene};
use reyvec_terrain::TerrainEdit;
use reyvec_vector::ShapeLibrary;

/// Что графике нужно от игры к кадру ([`crate::WindowRenderer::world_ask`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorldAsk {
    /// Время кадра (секунды сцены).
    pub time: f32,
    /// Забрать мир, готовый в потоке загрузки.
    pub poll: bool,
    /// Шагнуть 2D-мир к моменту кадра и отдать снимок (рисуется сцена «из файла»).
    pub flat: bool,
    /// Места тел сцены «3D» на это время сцены (рисуется сцена «3D»).
    pub space_time: Option<f32>,
    /// Кадр замрёт (сцену закрывает фон), если игра ничего не грузит: тогда игру не
    /// трогать, как и раньше (кадр не готовился вовсе).
    pub freeze_if_idle: bool,
}

/// Мир к кадру: то, что хозяин взял у игры по [`WorldAsk`].
#[derive(Clone, Debug, Default)]
pub struct WorldFeed {
    /// Новый мир, принятый из потока загрузки.
    pub accepted: Option<Accepted>,
    /// Чем кончилась последняя загрузка (вместе с `accepted`).
    pub last_load: Option<SceneLoadTime>,
    /// Снимок 2D-мира к кадру (`None` — 2D не шагал).
    pub scene: Option<Arc<Scene>>,
    /// Шаги логики по сценарию без окна (частицы шагают по ним).
    pub steps: Vec<PlayStep>,
    /// Идёт сценарий без окна.
    pub playing: bool,
    /// Мир сцены ещё грузится.
    pub loading: bool,
    /// Места тел, правки земли и вода сцены «3D» (`None` — без физики или не просили).
    pub space: Option<SpaceMotion>,
}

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

    /// Мир к кадру по просьбе графики: хозяин зовёт это перед
    /// [`crate::WindowRenderer::render`] и отдаёт результат в кадр. `library` — набор
    /// фигур графики ([`crate::WindowRenderer::shapes_mut`]): новые формы мира ложатся в
    /// него.
    fn world(&mut self, ask: &WorldAsk, library: &mut ShapeLibrary) -> WorldFeed {
        let mut feed = WorldFeed {
            loading: self.loading(),
            ..WorldFeed::default()
        };
        if ask.freeze_if_idle && !feed.loading {
            return feed;
        }
        if ask.poll
            && let Some(accepted) = self.poll(library)
        {
            feed.accepted = Some(accepted);
            feed.last_load = self.last_load();
        }
        if ask.flat {
            feed.steps = self.update(ask.time, library);
            feed.scene = Some(self.scene());
            feed.playing = self.playing();
        }
        if let Some(time) = ask.space_time {
            feed.space = self.space_motion(time);
        }
        feed
    }
}
