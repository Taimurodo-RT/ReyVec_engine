//! Ровность кадров (Дм.0): сколько длился каждый показанный кадр.
//!
//! Средний FPS скрывает рывки: 60 кадров в среднем бывают и при ровных 16,7 мс, и при
//! чередовании 10 и 30 мс. Для цели «60 кадров на встроенной Radeon» нужны ещё
//! медиана, «1 % худших» и самый долгий кадр. Первые [`WARMUP`] кадров не считаются:
//! в них грузятся шейдеры и сцена.

use std::time::Instant;

/// Сколько первых кадров пропустить.
pub const WARMUP: usize = 30;
/// Больше стольких длительностей не хранить (около трёх часов при 60 кадрах).
const MAX_SAMPLES: usize = 600_000;
/// Кадр длиннее этого уже не укладывается в 60 кадров в секунду.
pub const FRAME_60_MS: f32 = 1000.0 / 60.0;

/// Длительности показанных кадров.
#[derive(Debug, Default)]
pub struct FramePace {
    last: Option<Instant>,
    seen: usize,
    ms: Vec<f32>,
}

/// Итог: всё в миллисекундах.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaceSummary {
    /// Сколько кадров посчитано (без разогрева).
    pub frames: usize,
    /// Обычный кадр: половина кадров короче, половина длиннее.
    pub median_ms: f32,
    /// Граница одного процента самых долгих кадров.
    pub p99_ms: f32,
    /// Самый долгий кадр.
    pub worst_ms: f32,
    /// Сколько кадров длиннее 16,7 мс (не уложились в 60 кадров).
    pub over_60: usize,
}

impl FramePace {
    /// Кадр показан в момент `now`.
    pub fn shown(&mut self, now: Instant) {
        if let Some(last) = self.last.replace(now) {
            self.seen += 1;
            if self.seen > WARMUP && self.ms.len() < MAX_SAMPLES {
                self.ms
                    .push(now.duration_since(last).as_secs_f32() * 1000.0);
            }
        }
    }

    /// Прямо добавить длительность (для тестов).
    #[cfg(test)]
    fn push(&mut self, ms: f32) {
        self.ms.push(ms);
    }

    /// Итог или `None`, если кадров после разогрева не было.
    pub fn summary(&self) -> Option<PaceSummary> {
        PaceSummary::of(&self.ms)
    }
}

impl PaceSummary {
    /// Итог по длительностям кадров, мс; `None` — кадров нет.
    pub(crate) fn of(ms: &[f32]) -> Option<Self> {
        if ms.is_empty() {
            return None;
        }
        let mut sorted = ms.to_vec();
        sorted.sort_by(f32::total_cmp);
        let at = |q: f32| {
            let i = ((sorted.len() - 1) as f32 * q).round() as usize;
            sorted[i.min(sorted.len() - 1)]
        };
        Some(Self {
            frames: sorted.len(),
            median_ms: at(0.5),
            p99_ms: at(0.99),
            worst_ms: sorted[sorted.len() - 1],
            over_60: sorted.iter().filter(|&&m| m > FRAME_60_MS).count(),
        })
    }
}

impl PaceSummary {
    /// Строка для журнала и файла замера.
    pub fn describe(&self) -> String {
        format!(
            "кадр: обычный {:.2} мс, 1 % худших {:.2} мс, худший {:.2} мс; дольше 16,7 мс: {} из {}",
            self.median_ms, self.p99_ms, self.worst_ms, self.over_60, self.frames
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn warmup_frames_are_skipped() {
        let mut pace = FramePace::default();
        let start = Instant::now();
        // Первый кадр задаёт точку отсчёта, следующие WARMUP — разогрев.
        for i in 0..=WARMUP {
            pace.shown(start + Duration::from_millis(100 * i as u64));
        }
        assert_eq!(pace.summary(), None);
        let base = start + Duration::from_millis(100 * WARMUP as u64);
        pace.shown(base + Duration::from_millis(10));
        let s = pace.summary().unwrap();
        assert_eq!(s.frames, 1);
        assert!((s.median_ms - 10.0).abs() < 0.01, "{s:?}");
    }

    #[test]
    fn median_p99_worst_and_slow_count() {
        let mut pace = FramePace::default();
        for _ in 0..98 {
            pace.push(10.0);
        }
        pace.push(20.0);
        pace.push(40.0);
        let s = pace.summary().unwrap();
        assert_eq!(s.frames, 100);
        assert_eq!(s.median_ms, 10.0);
        assert_eq!(s.p99_ms, 20.0);
        assert_eq!(s.worst_ms, 40.0);
        assert_eq!(s.over_60, 2);
        assert!(s.describe().contains("2 из 100"));
    }
}
