//! Уровень-задачка (Жн.11): счёт ходов и отмена хода.
//!
//! Ход начинается в системе (толчок ящика в `blocks`, действие у «Места» в `signals`):
//! она ставит [`MoveMark`]. [`SceneWorld::update`] перед каждым шагом, пока мир спокоен
//! (ящики стоят, ничего не поворачивается), запоминает его состояние; начался ход —
//! это состояние уходит в историю. [`SceneWorld::undo`] возвращает последнее.

use super::*;

/// Ход начался на этом шаге.
#[derive(Resource, Default)]
pub(crate) struct MoveMark(pub(crate) bool);

/// Задачка уровня: история ходов.
#[derive(Resource, Default)]
pub(crate) struct Puzzle {
    pub(crate) history: Vec<SaveState>,
    /// Мир перед этим шагом, если он был спокоен.
    pub(crate) before: Option<SaveState>,
    /// Счёт уже записан в память (на первом шаге уровня — 0).
    pub(crate) written: bool,
}

/// Мир спокоен: ни один ящик не едет, ничего не поворачивается.
fn quiet(world: &mut World) -> bool {
    let mut q = world.query::<&super::blocks::Block>();
    if q.iter(world).any(|b| b.slide.is_some()) {
        return false;
    }
    let mut q = world.query::<&super::blocks::Turning>();
    q.iter(world).next().is_none()
}

impl SceneWorld {
    /// Перед шагом (Жн.11): запомнить спокойный мир.
    pub(super) fn puzzle_before(&mut self) {
        if !self.world.contains_resource::<Puzzle>() {
            return;
        }
        if !std::mem::replace(&mut self.world.resource_mut::<Puzzle>().written, true) {
            self.write_moves();
        }
        let before = quiet(&mut self.world).then(|| self.save());
        self.world.resource_mut::<Puzzle>().before = before;
    }

    /// После шага: начался ход — мир до него в историю.
    pub(super) fn puzzle_after(&mut self) {
        let moved = std::mem::take(&mut self.world.resource_mut::<MoveMark>().0);
        if !moved {
            return;
        }
        let Some(mut p) = self.world.get_resource_mut::<Puzzle>() else {
            return;
        };
        if let Some(s) = p.before.take() {
            p.history.push(s);
        }
        self.write_moves();
    }

    fn write_moves(&mut self) {
        let n = self
            .world
            .get_resource::<Puzzle>()
            .map_or(0, |p| p.history.len());
        let shared = self.progress();
        let mut m = reyvec_script::lock_progress(&shared);
        m.set(
            reyvec_script::Layer::Game,
            crate::PUZZLE_MOVES,
            reyvec_script::Value::Int(n as i64),
        );
    }

    /// Задачка ли уровень (Жн.11).
    pub fn is_puzzle(&self) -> bool {
        self.world.contains_resource::<Puzzle>()
    }

    /// Ходов сделано (Жн.11).
    pub fn puzzle_moves(&self) -> Option<usize> {
        self.world.get_resource::<Puzzle>().map(|p| p.history.len())
    }

    /// Отменить последний ход (Жн.11): мир — каким был до него. Ходов не было — `false`.
    /// `all` — отменить все: задачка с начала.
    pub fn undo(&mut self, all: bool) -> bool {
        let Some(s) = self.world.get_resource_mut::<Puzzle>().and_then(|mut p| {
            if all && !p.history.is_empty() {
                let first = p.history.swap_remove(0);
                p.history.clear();
                Some(first)
            } else {
                p.history.pop()
            }
        }) else {
            return false;
        };
        if let Err(e) = self.load(&s) {
            tracing::warn!("отмена хода: {e}");
        }
        self.write_moves();
        self.refresh();
        true
    }
}
