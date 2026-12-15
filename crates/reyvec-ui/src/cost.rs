//! Сколько времени процессора уходит на экраны (стабилизация UI, шаг 1).
//!
//! Экран сам меряет свои кадры: [`crate::UiScreen::advance`] и
//! [`crate::UiScreen::draw`], а внутри рисования — три дорогие части: сборку дерева
//! заново (`for`/`if` поменялись), пересчёт стилей и состояний и раскладку. Кто
//! показывает цифры (панель F1, замер), раз в секунду забирает накопленное
//! [`crate::UiScreen::take_cost`] и складывает экраны [`UiCost::add`].
//!
//! Бюджет экранов на кадр — 0,5 мс на RTX 5080 и 2 мс на встроенной Radeon
//! (`docs/roadmap/interfeys.md`, «Стабилизация»): это время процессора, видеокарта
//! рисует экраны отдельно.

use std::time::{Duration, Instant};

/// Бюджет экранов на кадр на RTX 5080, мс.
pub const BUDGET_MS: f64 = 0.5;

/// Накопленное время экранов за отрезок (обычно секунду).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiCost {
    /// Кадров в отрезке.
    pub frames: u32,
    /// Всё время экранов: ход времени, рисование, раскладка.
    pub total: Duration,
    /// Самый долгий кадр. У суммы экранов — сумма их худших кадров (оценка сверху).
    pub worst: Duration,
    /// Сборка дерева заново (`for`/`if` по данным, тема, язык).
    pub rebuild: Duration,
    /// Пересчёт стилей и состояний.
    pub restyle: Duration,
    /// Раскладка (Taffy) и строки текста.
    pub layout: Duration,
    /// Сколько раз собиралось дерево.
    pub rebuilds: u32,
    /// Сколько раз пересчитывались стили.
    pub restyles: u32,
    /// Сколько блоков при этом пересчитано (Ст.3: только те, у кого что-то поменялось).
    pub restyled_blocks: u32,
    /// Сколько раз шла раскладка (рисунок по ней — тоже).
    pub layouts: u32,
    /// Ст.4: из них раз, когда места блоков не поменялись и дерево раскладки взято
    /// прежнее — собирался только рисунок.
    pub reused_layouts: u32,
}

impl UiCost {
    /// Прибавить другой экран (или другой отрезок).
    pub fn add(&mut self, other: &UiCost) {
        self.frames = self.frames.max(other.frames);
        self.total += other.total;
        self.worst += other.worst;
        self.rebuild += other.rebuild;
        self.restyle += other.restyle;
        self.layout += other.layout;
        self.rebuilds += other.rebuilds;
        self.restyles += other.restyles;
        self.restyled_blocks += other.restyled_blocks;
        self.layouts += other.layouts;
        self.reused_layouts += other.reused_layouts;
    }

    /// Среднее время кадра, мс.
    pub fn mean_ms(&self) -> f64 {
        if self.frames == 0 {
            0.0
        } else {
            self.total.as_secs_f64() * 1000.0 / f64::from(self.frames)
        }
    }

    /// Худший кадр, мс.
    pub fn worst_ms(&self) -> f64 {
        self.worst.as_secs_f64() * 1000.0
    }

    /// Строка для панели F1 и замера.
    pub fn line(&self) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let over = if self.worst_ms() > BUDGET_MS {
            " — больше бюджета"
        } else {
            ""
        };
        format!(
            "Экраны: кадр {:.3} мс, худший {:.3} мс (бюджет {BUDGET_MS} мс){over}; \
             за {} кадров: сборка {}× {:.2} мс, стили {}× {:.2} мс (блоков {}), раскладка {}× {:.2} мс (без пересчёта мест {})",
            self.mean_ms(),
            self.worst_ms(),
            self.frames,
            self.rebuilds,
            ms(self.rebuild),
            self.restyles,
            ms(self.restyle),
            self.restyled_blocks,
            self.layouts,
            ms(self.layout),
            self.reused_layouts,
        )
    }
}

/// Счётчик внутри экрана: отрезок и текущий кадр.
#[derive(Debug, Default)]
pub(crate) struct CostMeter {
    span: UiCost,
    /// Время текущего кадра (ход времени + рисование), пока кадр не закрыт.
    frame: Duration,
    /// В текущем кадре что-то мерили.
    open: bool,
}

/// Какая дорогая часть рисования.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Part {
    Rebuild,
    Restyle,
    Layout,
}

impl CostMeter {
    /// Начался новый кадр: прежний закрывается. Зовёт [`crate::UiScreen::advance`].
    pub(crate) fn next_frame(&mut self) {
        if self.open {
            self.span.frames += 1;
            self.span.total += self.frame;
            self.span.worst = self.span.worst.max(self.frame);
        }
        self.frame = Duration::ZERO;
        self.open = false;
    }

    /// Прибавить время к текущему кадру.
    pub(crate) fn spent(&mut self, since: Instant) {
        self.frame += since.elapsed();
        self.open = true;
    }

    /// Раскладка взята прежняя (Ст.4).
    pub(crate) fn reused_layout(&mut self) {
        self.span.reused_layouts += 1;
    }

    /// Пересчитано стилей блоков (Ст.3).
    pub(crate) fn blocks(&mut self, n: u32) {
        self.span.restyled_blocks += n;
    }

    /// Прибавить время дорогой части (оно уже входит во время кадра).
    pub(crate) fn part(&mut self, part: Part, since: Instant) {
        let d = since.elapsed();
        match part {
            Part::Rebuild => {
                self.span.rebuild += d;
                self.span.rebuilds += 1;
            }
            Part::Restyle => {
                self.span.restyle += d;
                self.span.restyles += 1;
            }
            Part::Layout => {
                self.span.layout += d;
                self.span.layouts += 1;
            }
        }
    }

    /// Забрать накопленное (текущий кадр закрывается) и начать новый отрезок.
    pub(crate) fn take(&mut self) -> UiCost {
        self.next_frame();
        std::mem::take(&mut self.span)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_counted_when_the_next_one_starts() {
        let mut m = CostMeter::default();
        m.next_frame(); // ещё ничего не мерили — кадр не считается
        m.spent(Instant::now());
        m.next_frame();
        m.spent(Instant::now());
        let c = m.take();
        assert_eq!(c.frames, 2);
        assert!(c.worst <= c.total);
        assert_eq!(m.take().frames, 0);
    }

    #[test]
    fn screens_add_up() {
        let a = UiCost {
            frames: 60,
            total: Duration::from_millis(6),
            worst: Duration::from_micros(300),
            layouts: 2,
            ..UiCost::default()
        };
        let mut sum = a;
        sum.add(&a);
        assert_eq!(sum.frames, 60);
        assert_eq!(sum.total, Duration::from_millis(12));
        assert_eq!(sum.layouts, 4);
        assert!((sum.mean_ms() - 0.2).abs() < 1e-9);
        assert!(sum.line().contains("бюджет 0.5"));
        assert!(sum.line().contains("больше бюджета"));
    }
}
