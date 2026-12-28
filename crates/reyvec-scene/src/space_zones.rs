//! Зоны объёма: коробки вокруг мест предметов с `zone`. Герой вошёл — сигнал
//! `Entered`, вышел — `Left`; финиш — уровень пройден, флажок — новое место после
//! падения, ловушка ранит, пока герой внутри. Как зоны листа (9.11), но в объёме.

use glam::Vec3;
use reyvec_frame::Signal;
use reyvec_space::SpaceScene;

use super::{Event3, HERO_NAME, LEVEL_DONE, SpacePhysics};

/// Зона: какой предмет, коробка, что делает и внутри ли сейчас герой.
#[derive(Clone, Debug)]
pub(super) struct Zone {
    object: usize,
    center: Vec3,
    half: Vec3,
    finish: bool,
    checkpoint: bool,
    damage: u32,
    inside: bool,
}

impl SpacePhysics {
    /// Зоны из файла.
    pub(super) fn build_zones(&mut self, scene: &SpaceScene) {
        self.zones = scene
            .objects()
            .iter()
            .enumerate()
            .filter_map(|(object, o)| {
                let z = o.zone.as_ref()?;
                Some(Zone {
                    object,
                    center: Vec3::from(o.at),
                    half: Vec3::from(z.size) * 0.5,
                    finish: z.finish,
                    checkpoint: z.checkpoint,
                    damage: z.damage,
                    inside: false,
                })
            })
            .collect();
    }

    /// Шаг зон: кто вошёл, кто вышел, что от этого бывает.
    pub(super) fn zones_step(&mut self) {
        if self.zones.is_empty() {
            return;
        }
        let feet = self
            .walker
            .and_then(|id| self.world.walker_feet(id))
            .map(|(f, _)| Vec3::from(f));
        for i in 0..self.zones.len() {
            let z = &self.zones[i];
            // Спрятанная зона (скриптом или проводом Hide) не замечает героя.
            let inside = !self.is_hidden(z.object)
                && feet.is_some_and(|h| ((h - z.center).abs() - z.half).max_element() <= 0.0);
            let was = z.inside;
            let (object, finish, checkpoint, damage) = (z.object, z.finish, z.checkpoint, z.damage);
            self.zones[i].inside = inside;
            if inside && !was {
                self.zone_signal(object, Signal::Entered);
                if finish {
                    self.events.push(Event3 {
                        name: LEVEL_DONE.into(),
                        signal: Signal::Entered,
                    });
                }
                if checkpoint && let Some(f) = feet {
                    // Встаёт посреди флажка, на высоте ног, когда его коснулся.
                    let c = self.zones[i].center;
                    self.hero_home = [c.x, f.y, c.z];
                    self.zone_signal(object, Signal::Reached);
                }
            } else if !inside && was {
                self.zone_signal(object, Signal::Left);
            }
            if inside && damage > 0 {
                self.zone_hurt(damage);
            }
        }
    }

    /// Ловушка: ранит героя; у неуязвимого героя (без здоровья) — сразу на флажок.
    fn zone_hurt(&mut self, damage: u32) {
        if self.hero_health.1 > 0 {
            self.hurt_hero(damage);
            return;
        }
        if self.hero_safe > 0.0 || self.walker.is_none() {
            return;
        }
        self.hero_safe = super::HERO_SAFE;
        let h = self.hero_home;
        self.start_walk([h[0], h[1] + super::EYE_HEIGHT, h[2]]);
        self.events.push(Event3 {
            name: HERO_NAME.into(),
            signal: Signal::Broken,
        });
    }

    fn zone_signal(&mut self, object: usize, signal: Signal) {
        self.events.push(Event3 {
            name: self.names[object].clone(),
            signal,
        });
        self.fire(object, signal);
    }
}
