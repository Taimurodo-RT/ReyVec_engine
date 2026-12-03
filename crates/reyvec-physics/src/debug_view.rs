//! Отладочный показ физики (9.19): что видит физика, а не что нарисовано.
//!
//! Формы столкновений, сочленения и точки касания приходят из Rapier
//! (`DebugRenderPipeline`) как отрезки в координатах мира. Здесь только общие типы:
//! вид отрезка (по нему окно выбирает цвет) и отрезки 2D и 3D. Сами отрезки собирают
//! [`crate::physics::Physics::debug_lines`] и [`crate::physics3d::Physics3D::debug_lines`],
//! а сцена добавляет к ним провода логики и подписи.
//!
//! Показ считается только когда включён (F6 в песочнице), поэтому обычному кадру он
//! ничего не стоит.

/// Что за отрезок: от этого зависит цвет.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DebugKind {
    /// Подвижное тело, которое сейчас движется.
    Moving,
    /// Подвижное тело, которое уснуло (физика его не считает, пока не толкнут).
    Asleep,
    /// Неподвижное: пол, стены, уровень.
    Fixed,
    /// Кинематическое: двери, платформы, моторы, лента — их двигает логика, а не силы.
    Kinematic,
    /// Зона или кнопка: ловит касание, но не толкает.
    Sensor,
    /// Сочленение (шарнир, пружина, верёвка): от тела к телу.
    Joint,
    /// Касание: точка и направление, куда толкает.
    Contact,
    /// Герой или человечек.
    Walker,
    /// Провод логики (кнопка → дверь), молчит.
    Wire,
    /// Провод, по которому только что прошёл сигнал.
    WireLive,
}

impl DebugKind {
    /// Все виды по порядку (для легенды и счётчиков).
    pub const ALL: [Self; 10] = [
        Self::Moving,
        Self::Asleep,
        Self::Fixed,
        Self::Kinematic,
        Self::Sensor,
        Self::Joint,
        Self::Contact,
        Self::Walker,
        Self::Wire,
        Self::WireLive,
    ];

    /// Имя для легенды.
    pub fn label(self) -> &'static str {
        match self {
            Self::Moving => "движется",
            Self::Asleep => "уснуло",
            Self::Fixed => "неподвижное",
            Self::Kinematic => "двигает логика",
            Self::Sensor => "зона, кнопка",
            Self::Joint => "сочленение",
            Self::Contact => "касание",
            Self::Walker => "герой",
            Self::Wire => "провод",
            Self::WireLive => "сигнал",
        }
    }
}

/// Отрезок на плоскости, в координатах сцены.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line2 {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub kind: DebugKind,
}

/// Отрезок в пространстве, метры.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line3 {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub kind: DebugKind,
}

/// Больше стольких отрезков не собираем: показ должен оставаться лёгким даже на
/// большой сцене. Что не влезло, считается в `dropped`.
pub const MAX_LINES: usize = 40_000;

/// Отрезки физики и сколько не влезло.
#[derive(Clone, Debug, PartialEq)]
pub struct DebugLines<L> {
    pub lines: Vec<L>,
    /// Тел, которые не показаны: дальше радиуса или сверх [`MAX_LINES`].
    pub dropped: usize,
}

impl<L> Default for DebugLines<L> {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            dropped: 0,
        }
    }
}

impl<L> DebugLines<L> {
    /// Сколько отрезков вида `kind`.
    pub fn count(&self, kind: DebugKind) -> usize
    where
        L: HasKind,
    {
        self.lines.iter().filter(|l| l.kind() == kind).count()
    }
}

/// Вид отрезка (для общих счётчиков 2D и 3D).
pub trait HasKind {
    fn kind(&self) -> DebugKind;
}

impl HasKind for Line2 {
    fn kind(&self) -> DebugKind {
        self.kind
    }
}

impl HasKind for Line3 {
    fn kind(&self) -> DebugKind {
        self.kind
    }
}

/// Вид формы тела по его типу и сну (общая часть 2D и 3D).
pub(crate) fn body_kind(fixed: bool, kinematic: bool, sleeping: bool, sensor: bool) -> DebugKind {
    if sensor {
        DebugKind::Sensor
    } else if fixed {
        DebugKind::Fixed
    } else if kinematic {
        DebugKind::Kinematic
    } else if sleeping {
        DebugKind::Asleep
    } else {
        DebugKind::Moving
    }
}
