//! Часы игры (Бп.1): прогон быстрее жизни и ролик кадр в кадр.
//!
//! Обычно игра живёт по настенным часам: сколько прошло на самом деле, столько и в игре.
//! С ровным шагом (`--fixed-fps N`, как `--fixed-fps` у Godot) каждый нарисованный кадр —
//! ровно 1/N секунды игры, сколько бы он ни рисовался на самом деле. Видеокарта рисует
//! 300 кадров в секунду — игра идёт в пять раз быстрее жизни; кадр ролика пишется
//! дольше 1/60 секунды — в ролике всё равно ровные 60 кадров.
//!
//! Часы общие на всю программу: интерфейс, сюжет, переходы и сценарий спрашивают время
//! у [`now`] вместо `Instant::now()`. Счётчики скорости кадра (FPS, панель F1, замеры)
//! по-прежнему смотрят на настенные часы: они меряют, как быстро рисуется.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

struct Fixed {
    /// Настенный момент, от которого считаются кадры.
    base: Instant,
    /// Длина кадра, наносекунды.
    frame_ns: u64,
}

impl Fixed {
    fn new(fps: u32) -> Self {
        Self {
            base: Instant::now(),
            frame_ns: 1_000_000_000 / u64::from(fps.max(1)),
        }
    }

    fn fps(&self) -> u32 {
        (1_000_000_000 / self.frame_ns.max(1)) as u32
    }

    /// Момент после `frames` кадров.
    fn at(&self, frames: u64) -> Instant {
        self.base + Duration::from_nanos(self.frame_ns.saturating_mul(frames))
    }
}

static FIXED: OnceLock<Fixed> = OnceLock::new();
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// Включить ровный шаг: `fps` кадров на секунду игры. Один раз за запуск, до окна.
/// `false` — уже включён (с тем шагом, что был).
pub fn set_fixed(fps: u32) -> bool {
    FIXED.set(Fixed::new(fps)).is_ok()
}

/// Кадров на секунду игры при ровном шаге; `None` — часы настенные.
pub fn fixed_fps() -> Option<u32> {
    FIXED.get().map(Fixed::fps)
}

/// Новый кадр: при ровном шаге часы игры идут на один кадр вперёд.
pub fn tick() {
    if FIXED.get().is_some() {
        FRAMES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Сколько кадров отсчитано с включения ровного шага.
pub fn frames() -> u64 {
    FRAMES.load(Ordering::Relaxed)
}

/// «Сейчас» по часам игры. При ровном шаге — начало плюс кадры, иначе настенное время.
pub fn now() -> Instant {
    match FIXED.get() {
        Some(f) => f.at(frames()),
        None => Instant::now(),
    }
}

/// Сколько времени игры прошло с `t` (момента, взятого у [`now`]).
pub fn since(t: Instant) -> Duration {
    now().saturating_duration_since(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Часы программы общие, поэтому тест берёт свои, а общие не трогает: другие тесты
    /// живут по настенному времени.
    #[test]
    fn fixed_clock_moves_only_by_frames() {
        let f = Fixed::new(60);
        assert_eq!(f.fps(), 60);
        assert_eq!(Fixed::new(30).fps(), 30);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(f.at(0), f.base, "без кадров время игры стоит");
        let passed = f.at(90).duration_since(f.at(0)).as_secs_f64();
        assert!((passed - 1.5).abs() < 1e-6, "{passed}");
        // Час игры при 60 кадрах — ровно час, без накопленной ошибки.
        let hour = f.at(60 * 3600).duration_since(f.base).as_secs_f64();
        assert!((hour - 3600.0).abs() < 1e-3, "{hour}");
        assert!(fixed_fps().is_none(), "общие часы в тестах настенные");
    }
}
