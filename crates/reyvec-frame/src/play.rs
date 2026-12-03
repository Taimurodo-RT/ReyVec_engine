//! Игра по сценарию и загрузка мира (шаг Д.3в): что мир отдаёт графике, кроме снимка.

use crate::{Action, GameEvent};

/// Нажатие в сценарии без окна: в момент `at` (секунды сцены) действие нажато или
/// отпущено.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayInput {
    pub at: f64,
    pub action: Action,
    pub down: bool,
}

impl PlayInput {
    /// Держать `action` от `from` до `to`.
    pub fn hold(action: Action, from: f64, to: f64) -> [Self; 2] {
        [
            Self {
                at: from,
                action,
                down: true,
            },
            Self {
                at: to,
                action,
                down: false,
            },
        ]
    }
}

/// Сценарий игры для кадров без окна: герой встаёт в `start`, нажатия идут по времени.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayScript {
    pub start: Option<[f64; 2]>,
    pub inputs: Vec<PlayInput>,
}

/// Один шаг логики по сценарию: когда кончился, сколько длился, события мира после
/// него и где герой. По ним графика шагает частицы вместе с логикой.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayStep {
    pub time: f64,
    pub dt: f32,
    pub events: Vec<(u64, GameEvent)>,
    pub player: Option<[f64; 2]>,
}

/// Новый мир принят.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accepted {
    /// Другой файл сцены (а не правка того же): прежнее состояние не переносится.
    pub fresh: bool,
    /// Номер мира, который рисовался до этого.
    pub old_generation: u64,
}

/// Чем закончилась загрузка файла сцены в фоне — для строки «Загрузка» на панели.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLoadTime {
    pub shapes: usize,
    pub background_ms: f64,
    pub frame_ms: f64,
}
