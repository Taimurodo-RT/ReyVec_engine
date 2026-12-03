//! Счётчики служб для панели.

/// Счётчики для панели.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhysicsStats {
    /// Тела, которые двигает физика (без уровня и героя).
    pub bodies: usize,
    /// Из них спят: стоят и не считаются, пока их не тронут.
    pub sleeping: usize,
    pub joints: usize,
    /// Сколько сочленений порвалось с начала сцены.
    pub broken: usize,
    /// Мягкие тела (с кусками порванных) и их частицы.
    pub soft: usize,
    pub particles: usize,
    /// Время последнего шага физики, мс.
    pub step_ms: f64,
}
