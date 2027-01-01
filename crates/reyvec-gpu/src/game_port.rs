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
use reyvec_space_draw::{SpaceDraw, StageView};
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
    /// Откуда графика смотрит на сцену «3D» (вместе с `space_time`): по нему мир
    /// собирает кадр (Ар.5в).
    pub space_view: Option<StageView>,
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
    /// Кадр сцены «3D», собранный миром (Ар.5в; `None` — не просили или сцены нет).
    pub space: Option<SpaceDraw>,
}

/// Игра для кадров без окна (`headless.rs`): там хозяин — сама проверка. Окно
/// (`WindowRenderer`) игру не видит вовсе: программа берёт у игры мир по
/// [`WorldAsk`] сама ([`GamePort::world`] — общий порядок).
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

    /// Кадр сцены «3D» на время `time` при взгляде `view` (Ар.5в): мир шагает физику,
    /// повторяет правки скриптов у копии для рисования и собирает кадр. `None` — сцены
    /// ещё нет.
    fn space_draw(&mut self, time: f32, view: &StageView) -> Option<SpaceDraw>;
    /// Прочесть файл сцены «3D» и принять его (физика заново): `false` — рисуется
    /// прежняя (кадры без окна; в окне программа зовёт игру сама).
    fn space_load(&mut self, text: &str, dir: Option<&Path>) -> bool;
    /// Общее сцены «3D» без кадра (`SpaceDraw` с пустым кадром): кадры без окна узнают
    /// сцену до первого кадра, чтобы построить сетки форм заранее.
    fn space_look(&self) -> Option<SpaceDraw>;
    /// Пример сцены «3D», когда своего файла нет (текст файла сцены).
    fn space_example(&self) -> &'static str;
    /// Рисовать сцену из текста `text` без новой физики (проверка кадров: кадр «до» правки
    /// уровня), пока не позовут [`Self::space_draw_back`]. `false` — не прочлась.
    fn space_draw_other(&mut self, text: &str) -> bool;
    /// Вернуть сцену, которую подменил [`Self::space_draw_other`].
    fn space_draw_back(&mut self);

    /// Мир с объёмом и листом (С.4): где лист стоит в объёме. `None` — обычные сцены
    /// (2D-уровень, сцена «3D» отдельно). Графика узнаёт это один раз, когда хозяин
    /// открывает мир ([`crate::WindowRenderer::set_world_sheet`]).
    fn sheet(&self) -> Option<reyvec_frame::Sheet> {
        None
    }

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
        if let (Some(time), Some(view)) = (ask.space_time, ask.space_view) {
            feed.space = self.space_draw(time, &view);
        }
        feed
    }
}
