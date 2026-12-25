//! Арена объёма (Жн.17 в 3D): бой в закрытом месте. Поле `arena` у предмета: коробка
//! `size` вокруг его места. Герой вошёл ногами — встают двери (`doors`, до того
//! спрятаны), выходит первая волна врагов (`waves`). Пока враги волны ждут, они спят:
//! не видны, своего человечка у них нет, их не бьют. Все враги волны разбиты — выходит
//! следующая; последняя — двери прячутся, видны награды (`reward`). С `pick` награда
//! одна: E у одной — прочие пропадают. Герой погиб и встал в начале — двери прячутся,
//! живые враги арены снова спят; разбитые не возвращаются.

use glam::Vec3;
use reyvec_game::physics3d::WalkerSize;
use reyvec_space::SpaceScene;

use super::SpacePhysics;

/// Что делает арена сейчас.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArenaState {
    /// Ждёт героя.
    Waiting,
    /// Идёт волна с этим номером.
    Wave(usize),
    /// Победа: награды видны.
    Won,
    /// Награда выбрана.
    Picked,
}

/// Арена в мире объёма: номера предметов в файле.
#[derive(Clone, Debug)]
pub(super) struct Arena {
    center: Vec3,
    half: Vec3,
    waves: Vec<Vec<usize>>,
    doors: Vec<usize>,
    reward: Vec<usize>,
    pick: bool,
    pub(super) state: ArenaState,
}

impl SpacePhysics {
    /// Арены из файла: двери и награды спрятаны, враги волн спят.
    pub(super) fn build_arenas(&mut self, scene: &SpaceScene) {
        let find = |names: &[String]| -> Vec<usize> {
            names
                .iter()
                .filter_map(|n| self.names.iter().position(|m| m == n))
                .collect()
        };
        let mut arenas = Vec::new();
        for o in scene.objects() {
            let Some(a) = &o.arena else { continue };
            arenas.push(Arena {
                center: Vec3::from(o.at),
                half: Vec3::from(a.size) * 0.5,
                waves: a.waves.iter().map(|w| find(w)).collect(),
                doors: find(&a.doors),
                reward: find(&a.reward),
                pick: a.pick,
                state: ArenaState::Waiting,
            });
        }
        for a in &arenas {
            for &o in a.doors.iter().chain(&a.reward) {
                self.set_hidden(o, true);
            }
            for &o in a.waves.iter().flatten() {
                self.sleep_npc(o);
            }
        }
        self.arenas = arenas;
    }

    /// Враг уходит спать: человечка нет, предмет спрятан.
    fn sleep_npc(&mut self, object: usize) {
        let Some(k) = self.npcs.iter().position(|n| n.object == object) else {
            return;
        };
        let mut npc = self.npcs.remove(k);
        self.world.remove_walker(npc.walker);
        npc.path.clear();
        npc.stagger = 0.0;
        self.set_hidden(object, true);
        self.sleepers.push(npc);
    }

    /// Враг просыпается на своём месте.
    fn wake_npc(&mut self, object: usize) {
        let Some(k) = self.sleepers.iter().position(|s| s.object == object) else {
            return;
        };
        let mut npc = self.sleepers.remove(k);
        npc.walker = self.world.add_walker(
            npc.home,
            WalkerSize {
                ledge: npc.entry.climb.max(0.0),
                ..WalkerSize::default()
            },
        );
        npc.repath = 0.0;
        self.set_hidden(object, false);
        self.npcs.push(npc);
    }

    /// Шаг арен: вход героя, конец волны, победа.
    pub(super) fn arenas_step(&mut self) {
        if self.arenas.is_empty() {
            return;
        }
        let hero = self
            .walker
            .and_then(|id| self.world.walker_feet(id))
            .map(|(f, _)| Vec3::from(f));
        for i in 0..self.arenas.len() {
            let a = &self.arenas[i];
            match a.state {
                ArenaState::Waiting => {
                    let inside =
                        hero.is_some_and(|h| ((h - a.center).abs() - a.half).max_element() <= 0.0);
                    if inside {
                        let doors = a.doors.clone();
                        for o in doors {
                            self.set_hidden(o, false);
                        }
                        self.start_wave(i, 0);
                    }
                }
                ArenaState::Wave(w) => {
                    let alive = a.waves[w]
                        .iter()
                        .any(|o| self.npcs.iter().any(|n| n.object == *o));
                    if !alive {
                        self.start_wave(i, w + 1);
                    }
                }
                ArenaState::Won | ArenaState::Picked => {}
            }
        }
    }

    /// Волна `w` арены `i` выходит; волн больше нет — победа.
    fn start_wave(&mut self, i: usize, w: usize) {
        let a = &self.arenas[i];
        if let Some(wave) = a.waves.get(w) {
            let wave = wave.clone();
            self.arenas[i].state = ArenaState::Wave(w);
            for o in wave {
                self.wake_npc(o);
            }
            // Волна, в которой все уже разбиты, кончается на следующем шаге.
            return;
        }
        let (doors, reward) = (a.doors.clone(), a.reward.clone());
        for o in doors {
            self.set_hidden(o, true);
        }
        for o in reward {
            self.set_hidden(o, false);
        }
        self.arenas[i].state = ArenaState::Won;
    }

    /// Герой погиб: идущие арены — заново (двери прячутся, живые враги спят).
    pub(super) fn arenas_reset(&mut self) {
        for i in 0..self.arenas.len() {
            if !matches!(self.arenas[i].state, ArenaState::Wave(_)) {
                continue;
            }
            let a = self.arenas[i].clone();
            for o in a.doors {
                self.set_hidden(o, true);
            }
            for o in a.waves.into_iter().flatten() {
                self.sleep_npc(o);
            }
            self.arenas[i].state = ArenaState::Waiting;
        }
    }

    /// Взяли награду `object` (E у «Места»): у арены с `pick` прочие пропадают.
    pub(super) fn arena_picked(&mut self, object: usize) {
        for i in 0..self.arenas.len() {
            let a = &self.arenas[i];
            if !(a.pick && a.state == ArenaState::Won && a.reward.contains(&object)) {
                continue;
            }
            let reward = a.reward.clone();
            for o in reward {
                self.set_hidden(o, true);
            }
            self.arenas[i].state = ArenaState::Picked;
        }
    }
}
