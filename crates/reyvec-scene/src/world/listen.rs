//! Где слушает герой (Зф.2): акустика места — под водой, в зоне с акустикой или как у
//! уровня. Считается каждый шаг перед снимком; звук сам плавно переходит от одной к
//! другой (служба звука сменяет цепочку эффектов за 0,6 с).

use bevy_ecs::prelude::*;

use super::water::WaterRes;
use super::{GlobalPlacement, LevelAcoustics, Player, Zone};

/// Акустика зоны (Зф.2): пока уши героя в зоне, звуки звучат так.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct ZoneSound(pub(super) reyvec_frame::Acoustics);

/// Уши героя: середина верхней четверти его прямоугольника (голова).
fn ears(p: &Player) -> [f64; 2] {
    let half = p.tuning.half();
    [p.body.pos[0], p.body.pos[1] + half[1] * 0.5]
}

/// Кто важнее: под водой — всегда глухо; иначе самая маленькая зона с акустикой, в
/// которой уши (пещера внутри зала — пещера); вне зон — акустика уровня (файл или
/// скрипт `scene.acoustics`).
pub(super) fn listen(
    players: Query<&Player>,
    zones: Query<(&Zone, &ZoneSound, &GlobalPlacement)>,
    water: Res<WaterRes>,
    mut level: ResMut<LevelAcoustics>,
) {
    let base = level.now();
    let Some(hero) = players.iter().max_by_key(|p| p.controlled) else {
        level.here = base;
        return;
    };
    let at = ears(hero);
    let wet = water
        .list
        .iter()
        .any(|b| b.water.sample([at[0] as f32, at[1] as f32, 0.0]).is_some());
    level.here = if wet {
        reyvec_frame::Acoustics::UNDERWATER
    } else {
        zones
            .iter()
            .filter_map(|(z, sound, g)| {
                let area = z.area(g);
                let size = (area.max[0] - area.min[0]) * (area.max[1] - area.min[1]);
                area.contains(at).then_some((size, sound.0))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(base, |(_, a)| a)
    };
}
