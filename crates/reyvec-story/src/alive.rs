//! Живые портреты новеллы (Нв.7): персонаж в кадре дышит, моргает и шевелит губами,
//! пока печатается его реплика.
//!
//! Всё считается от одного времени кадра, без случайностей: одно и то же время даёт
//! одну и ту же картинку (снимки сценариев и тесты повторяются).
//!
//! Картинки — рядом с портретом настроения: к `zloy.png` автор кладёт `zloy.glaza.png`
//! (глаза закрыты) и `zloy.rot.png` (рот открыт). Нет файла — этой жизни у портрета нет,
//! остальное работает. Имена с точкой не считаются настроениями
//! ([`crate::portraits::moods`]).

use std::path::{Path, PathBuf};

/// Приставка картинки «глаза закрыты»: `<настроение>.glaza.png`.
pub const BLINK: &str = "glaza";
/// Приставка картинки «рот открыт»: `<настроение>.rot.png`.
pub const MOUTH: &str = "rot";

/// Сколько длится вдох-выдох, секунды.
pub const BREATH_PERIOD: f32 = 3.6;
/// На сколько точек экрана (из 1080 по высоте) персонаж приподнимается на вдохе.
pub const BREATH_RISE: f32 = 3.0;
/// Сколько глаза закрыты при моргании, секунды.
pub const BLINK_TIME: f32 = 0.13;
/// Между морганиями от `BLINK_MIN` до `BLINK_MIN + BLINK_SPREAD` секунд.
pub const BLINK_MIN: f32 = 2.6;
pub const BLINK_SPREAD: f32 = 2.8;
/// Слог: рот открыт и закрыт по очереди, секунды на каждое.
pub const SYLLABLE: f32 = 0.11;

/// Насколько персонаж на месте `spot` приподнят в миг `t`: от 0 до [`BREATH_RISE`]
/// точек вверх (экран сдвигает картинку на минус это число). У мест свой сдвиг фазы,
/// чтобы трое не дышали хором.
pub fn breath(t: f32, spot: usize) -> f32 {
    let phase = spot as f32 * 1.3;
    let s = (t / BREATH_PERIOD * std::f32::consts::TAU + phase).sin();
    (s + 1.0) * 0.5 * BREATH_RISE
}

/// Закрыты ли глаза у персонажа на месте `spot` в миг `t`. Промежутки между морганиями
/// разные (свои у каждого места), но для одного времени всегда одни и те же.
pub fn blinking(t: f32, spot: usize) -> bool {
    if t < 0.0 {
        return false;
    }
    // Идём по морганиям с начала: их немного (раз в 3–5 секунд), а `t` растёт только
    // за время разговора.
    let mut start = 0.0;
    let mut n = 0u32;
    loop {
        let gap = BLINK_MIN + BLINK_SPREAD * noise(n, spot as u32);
        let blink = start + gap;
        if t < blink {
            return false;
        }
        if t < blink + BLINK_TIME {
            return true;
        }
        start = blink + BLINK_TIME;
        n += 1;
        if n > 100_000 {
            return false;
        }
    }
}

/// Открыт ли рот у говорящего в миг `t` от начала печати реплики: слоги по очереди,
/// каждый четвёртый чуть длиннее, чтобы не звучало метрономом.
pub fn mouth_open(t: f32) -> bool {
    if t < 0.0 {
        return false;
    }
    let step = (t / SYLLABLE) as u32;
    // Четвёртый слог — пауза (рот закрыт два шага подряд).
    step.is_multiple_of(2) && step % 8 != 6
}

/// Картинка жизни рядом с портретом `face`: `zloy.png` → `zloy.<kind>.<расш.>` с любым
/// расширением картинки. Нет такой — `None`.
pub fn variant(face: &Path, kind: &str) -> Option<PathBuf> {
    let dir = face.parent()?;
    let stem = face.file_stem()?.to_string_lossy();
    crate::portraits::EXTS.iter().find_map(|ext| {
        let p = dir.join(format!("{stem}.{kind}.{ext}"));
        p.is_file().then_some(p)
    })
}

/// Число от 0 до 1 по номеру и месту: «случайное», но всегда одинаковое.
fn noise(n: u32, spot: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ spot.wrapping_mul(0x85EB_CA6B) ^ 0x27D4_EB2F;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breathing_rises_and_falls_and_spots_are_out_of_step() {
        let samples: Vec<f32> = (0..100).map(|i| breath(i as f32 * 0.036, 0)).collect();
        let (lo, hi) = samples
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        assert!(lo >= 0.0 && hi <= BREATH_RISE + 1e-4);
        assert!(hi - lo > BREATH_RISE * 0.9, "за вдох-выдох всё поднятие");
        assert!(
            (breath(1.0, 0) - breath(1.0, 1)).abs() > 0.1,
            "места дышат не хором"
        );
    }

    #[test]
    fn eyes_close_briefly_every_few_seconds() {
        let step = 0.01;
        let mut closed = 0;
        let mut blinks = 0;
        let mut was = false;
        for i in 0..6000 {
            let now = blinking(i as f32 * step, 2);
            if now {
                closed += 1;
            }
            if now && !was {
                blinks += 1;
            }
            was = now;
        }
        // 60 секунд: моргание раз в 2,6–5,4 секунды.
        assert!((11..=24).contains(&blinks), "морганий за минуту: {blinks}");
        let share = closed as f32 / 6000.0;
        assert!(share < 0.06, "глаза почти всегда открыты: {share}");
        assert_eq!(
            blinking(17.3, 2),
            blinking(17.3, 2),
            "одно время — одна картинка"
        );
        assert!(!blinking(1.0, 0), "сразу после начала не моргает");
    }

    #[test]
    fn mouth_opens_and_closes_by_syllables() {
        let opens = (0..80)
            .filter(|i| mouth_open(*i as f32 * SYLLABLE + 0.01))
            .count();
        assert!(
            (30..=40).contains(&opens),
            "открыт около половины слогов: {opens}"
        );
        assert!(mouth_open(0.01));
        assert!(!mouth_open(SYLLABLE + 0.01));
    }

    #[test]
    fn variants_sit_next_to_the_mood_picture() {
        let dir = std::env::temp_dir().join(format!("reyvec-alive-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let face = dir.join("zloy.png");
        std::fs::write(&face, b"x").unwrap();
        std::fs::write(dir.join("zloy.glaza.webp"), b"x").unwrap();
        assert_eq!(variant(&face, BLINK), Some(dir.join("zloy.glaza.webp")));
        assert_eq!(variant(&face, MOUTH), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
