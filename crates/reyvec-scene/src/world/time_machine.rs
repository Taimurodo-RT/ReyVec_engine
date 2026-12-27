//! Машина времени (Пв.1), первый шаг: мир сам запоминает себя раз в секунду времени
//! сцены (последние [`KEEP`] снимков), команда «назад N» возвращает его на N секунд.
//!
//! Снимок — то же [`SaveState`], что пишет сохранение, только без воды и земли (их байты
//! большие, а для отмотки боя они не нужны: вода и земля остаются, как сейчас). После
//! отмотки снимки «из будущего» стираются: дальше идёт новая ветка.

use std::collections::VecDeque;

use bevy_ecs::prelude::Resource;

use super::save::SaveState;

/// Раз во сколько секунд времени сцены — снимок.
pub const EVERY: f64 = 1.0;
/// Сколько снимков держать (столько секунд назад можно отмотать).
pub const KEEP: usize = 60;

#[derive(Resource, Default)]
pub(crate) struct TimeMachine {
    /// Время сцены и снимок, от старых к новым.
    shots: VecDeque<(f64, SaveState)>,
}

impl TimeMachine {
    /// Пора ли снимать в момент `now`. Время пошло назад (сцену начали заново) —
    /// старые снимки уже не про этот мир.
    pub(crate) fn due(&mut self, now: f64) -> bool {
        match self.shots.back() {
            Some(&(t, _)) if now < t => {
                self.shots.clear();
                true
            }
            Some(&(t, _)) => now >= t + EVERY,
            None => true,
        }
    }

    pub(crate) fn push(&mut self, now: f64, mut shot: SaveState) {
        shot.water.clear();
        shot.earth.clear();
        self.shots.push_back((now, shot));
        while self.shots.len() > KEEP {
            self.shots.pop_front();
        }
    }

    /// Снимок не позже `now - back` (или самый старый, если так далеко не помним); всё,
    /// что новее, стирается.
    pub(crate) fn take(&mut self, now: f64, back: f64) -> Option<(f64, SaveState)> {
        let want = now - back;
        let i = self
            .shots
            .iter()
            .rposition(|(t, _)| *t <= want + 1e-9)
            .unwrap_or(0);
        self.shots.truncate(i + 1);
        self.shots.back().cloned()
    }

    /// Сколько секунд назад можно отмотать.
    pub(crate) fn reach(&self, now: f64) -> f64 {
        self.shots.front().map_or(0.0, |(t, _)| now - t)
    }
}
