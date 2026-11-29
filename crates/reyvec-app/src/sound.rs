//! Звук событий игры (6.7): какой звук, насколько громко и с какой стороны.

use reyvec_audio::{Knock, Sound};
use reyvec_scene::GameEvent;

/// Звук события, громкость в децибелах и место в сцене (для положения слева направо).
/// У числа урона своего звука нет: его слышно как попадание.
pub(crate) fn sound_for(event: &GameEvent) -> Option<(Sound, f32, [f32; 2])> {
    Some(match *event {
        GameEvent::Run { at, .. } => (Sound::Step, -12.0, at),
        GameEvent::Pickup { at } => (Sound::Pickup, -8.0, at),
        GameEvent::Jumped { at } => (Sound::Jump, -9.0, at),
        // Чем сильнее упал, тем громче (с 4 единиц в секунду уже в полную силу).
        GameEvent::Landed { at, speed } => (Sound::Land, -18.0 + 4.5 * speed.min(4.0), at),
        GameEvent::Dashed { at, .. } => (Sound::Dash, -8.0, at),
        GameEvent::Swing { at, .. } => (Sound::Swing, -9.0, at),
        GameEvent::Hit { at, .. } => (Sound::Hit, -2.0, at),
        GameEvent::Hurt { at, .. } => (Sound::Hurt, -4.0, at),
        GameEvent::Died { at } => (Sound::Land, 0.0, at),
        GameEvent::Damage { .. } | GameEvent::Zone { .. } => return None,
        // Отклик скрипта (9.10): звук того же события игры, если он его просит.
        GameEvent::Cue { sound: false, .. } => return None,
        GameEvent::Cue { .. } => return sound_for(&event.plain()),
        // Удар тел (9.6): чем сильнее, тем громче (с 4 единиц в секунду — в полную силу).
        GameEvent::Impact {
            at,
            speed,
            material,
        } => {
            use reyvec_scene::Material as M;
            let knock = match material {
                M::Wood => Knock::Wood,
                M::Metal => Knock::Metal,
                M::Stone => Knock::Stone,
                M::Rubber => Knock::Rubber,
            };
            (Sound::Knock(knock), -22.0 + 5.0 * speed.min(4.0), at)
        }
    })
}

/// Положение слева направо (-1…1) для точки сцены `x` при камере с серединой
/// `center`, приближением `zoom` и отношением сторон окна `aspect`. Край экрана — 0,8:
/// совсем в одно ухо звучит неестественно.
pub(crate) fn pan_for(x: f32, center: f64, zoom: f64, aspect: f64) -> f32 {
    let screen = (f64::from(x) - center) * zoom / aspect.max(1e-3);
    (screen.clamp(-1.0, 1.0) * 0.8) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harder_landing_is_louder_and_hit_is_loudest() {
        let soft = sound_for(&GameEvent::Landed {
            at: [0.0, 0.0],
            speed: 0.5,
        })
        .unwrap();
        let hard = sound_for(&GameEvent::Landed {
            at: [0.0, 0.0],
            speed: 6.0,
        })
        .unwrap();
        assert!(hard.1 > soft.1 && hard.1 <= 0.0);
        let hit = sound_for(&GameEvent::Hit {
            at: [0.0, 0.0],
            dir: 1.0,
        })
        .unwrap();
        assert_eq!(hit.0, Sound::Hit);
        let step = sound_for(&GameEvent::Run {
            at: [0.0, 0.0],
            dir: 1.0,
        })
        .unwrap();
        assert!(hit.1 > step.1, "удар громче шага");
        let knock = |speed| {
            sound_for(&GameEvent::Impact {
                at: [0.0, 0.0],
                speed,
                material: reyvec_scene::Material::Metal,
            })
            .unwrap()
        };
        assert_eq!(knock(1.0).0, Sound::Knock(Knock::Metal));
        assert!(knock(4.0).1 > knock(1.0).1 && knock(9.0).1 <= 0.0);
    }

    #[test]
    fn pan_follows_the_screen_side() {
        assert_eq!(pan_for(0.0, 0.0, 1.0, 16.0 / 9.0), 0.0);
        assert!(pan_for(1.0, 0.0, 1.0, 16.0 / 9.0) > 0.4);
        assert!(pan_for(-5.0, 0.0, 1.0, 16.0 / 9.0) == -0.8);
    }
}
