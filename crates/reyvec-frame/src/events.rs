//! Новые события игры (шаг Д.6, `docs/engine-modules.md`).
//!
//! Снимок мира (`Scene::events`) несёт события последних шагов с номером шага, и одно
//! событие лежит в нескольких снимках подряд. Каждая служба, которой нужны события
//! (частицы в графике, звук и интерфейс в программе), держит свой [`EventCursor`] и
//! получает каждое событие ровно один раз, не спрашивая другую службу.

use crate::GameEvent;

/// Сколько шагов назад может уйти номер, пока мир считается тем же. Если последний шаг
/// снимка меньше прошлого больше чем на столько, мир начался заново и счёт идёт сначала.
const RESTART_GAP: u64 = 64;

/// Докуда служба уже прочитала события игры.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventCursor {
    seen: u64,
}

impl EventCursor {
    /// Новые события снимка: шаг, номер события в снимке (для зерна случайности) и само
    /// событие. Прочитанное второй раз не отдаётся.
    pub fn fresh(&mut self, events: &[(u64, GameEvent)]) -> Vec<(u64, usize, GameEvent)> {
        if events
            .last()
            .is_some_and(|&(s, _)| s + RESTART_GAP < self.seen)
        {
            self.seen = 0;
        }
        let out = events
            .iter()
            .enumerate()
            .filter(|(_, (step, _))| *step > self.seen)
            .map(|(i, &(step, event))| (step, i, event))
            .collect();
        if let Some(&(s, _)) = events.last() {
            self.seen = self.seen.max(s);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jump(step: u64) -> (u64, GameEvent) {
        (step, GameEvent::Jumped { at: [0.0, 0.0] })
    }

    #[test]
    fn each_event_is_read_once() {
        let mut c = EventCursor::default();
        assert_eq!(c.fresh(&[jump(1), jump(2)]).len(), 2);
        // Следующий снимок повторяет шаг 2 и добавляет 3.
        let next = c.fresh(&[jump(2), jump(3)]);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].0, 3);
        assert!(c.fresh(&[jump(3)]).is_empty());
    }

    #[test]
    fn restarted_world_is_read_again() {
        let mut c = EventCursor::default();
        c.fresh(&[jump(500)]);
        assert_eq!(c.fresh(&[jump(1)]).len(), 1);
    }

    #[test]
    fn two_readers_do_not_steal_from_each_other() {
        let events = [jump(1)];
        let (mut sound, mut particles) = (EventCursor::default(), EventCursor::default());
        assert_eq!(sound.fresh(&events).len(), 1);
        assert_eq!(particles.fresh(&events).len(), 1);
    }
}
