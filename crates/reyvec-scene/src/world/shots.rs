//! Снаряды врагов (Дм.3, `scene.shoot`): летят прямо, ранят героя касанием, гаснут о
//! твёрдое уровня или через [`SHOT_LIFE`] секунд. Это не тела физики: камешек или
//! искра стрелка — лёгкая точка, которую мир двигает сам. В сохранение не попадают
//! (через три секунды их всё равно нет).

use super::*;
use reyvec_game::space::Filter;

/// Сколько секунд летит снаряд, если ни во что не попал.
pub(super) const SHOT_LIFE: f64 = 3.0;
/// Радиус снаряда: им он касается героя и стен, таким рисуется.
pub(super) const SHOT_R: f64 = 0.03;
/// Больше стольких снарядов разом не бывает: лишний выстрел гасит самый старый.
const SHOTS_MAX: usize = 64;
/// Цвет снаряда (тёплая искра, видна и в лесу, и в мастерской).
const SHOT_COLOR: Color = Color::linear(1.0, 0.36, 0.04, 1.0);

/// Один снаряд.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shot {
    pub(super) at: [f64; 2],
    pub(super) vel: [f64; 2],
    pub(super) damage: u32,
    /// Сколько секунд уже летит.
    pub(super) age: f64,
}

/// Летящие снаряды мира.
#[derive(Resource, Default)]
pub(super) struct Shots(pub(super) Vec<Shot>);

impl Shots {
    pub(super) fn add(&mut self, at: [f64; 2], vel: [f64; 2], damage: u32) {
        if self.0.len() >= SHOTS_MAX {
            self.0.remove(0);
        }
        self.0.push(Shot {
            at,
            vel,
            damage,
            age: 0.0,
        });
    }

    /// Снаряды для рисования: круг единичной фигуры `circle` в месте каждого.
    pub(super) fn draw(&self, circle: Option<ShapeId>, out: &mut Vec<phys::FreeItem>) {
        let Some(id) = circle else {
            return;
        };
        for s in &self.0 {
            out.push(phys::FreeItem {
                id,
                tint: SHOT_COLOR,
                affine: Affine::translate((s.at[0] - SHOT_R, s.at[1] - SHOT_R))
                    * Affine::scale(SHOT_R * 2.0),
                place: GlobalPlacement {
                    // Над уровнем и врагами, под нитками физики.
                    depth: 1e6,
                    group: u64::MAX,
                    dynamic: true,
                    ..GlobalPlacement::ROOT
                },
            });
        }
    }
}

/// Шаг снарядов: летят, гаснут о твёрдое (облачко) или о героя (ранит).
pub(super) fn fly_shots(
    mut shots: ResMut<Shots>,
    solids: Res<Solids>,
    mut players: Query<&mut Player>,
    mut events: ResMut<Events>,
    mut combat: ResMut<Combat>,
) {
    if shots.0.is_empty() || combat.hit_stop > 0.0 {
        return;
    }
    let dt = crate::STEP.as_secs_f64();
    let level = super::play::solid_space(&solids);
    let f = Filter::default().slopes(true);
    let step = events.step;
    let mut keep = Vec::with_capacity(shots.0.len());
    for mut s in std::mem::take(&mut shots.0) {
        s.age += dt;
        if s.age > SHOT_LIFE {
            continue;
        }
        let b = Aabb::around(s.at, [SHOT_R, SHOT_R]);
        let delta = [s.vel[0] * dt, s.vel[1] * dt];
        let (t, hit) = level.cast(b, delta, &f);
        s.at = [s.at[0] + delta[0] * t, s.at[1] + delta[1] * t];
        let b = Aabb::around(s.at, [SHOT_R, SHOT_R]);
        let mut gone = false;
        for mut p in &mut players {
            if p.body.bounds(&p.tuning).overlaps(&b) {
                let from = s.at[0] - s.vel[0].signum() * 0.1;
                super::play::hurt_hero(&mut p, s.damage, from, step, &mut events, &mut combat);
                gone = true;
                break;
            }
        }
        if !gone && hit.is_some() {
            events.list.push_back((
                step,
                GameEvent::Cue {
                    at: [s.at[0] as f32, s.at[1] as f32],
                    cue: crate::Cue::Puff,
                    power: 0.3,
                    dir: 0.0,
                    sound: true,
                    burst: true,
                },
            ));
            gone = true;
        }
        if !gone {
            keep.push(s);
        }
    }
    shots.0 = keep;
}
