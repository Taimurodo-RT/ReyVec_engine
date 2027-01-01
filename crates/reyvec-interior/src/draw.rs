//! Окно с интерьером для рисования (ФИ.2в): простые данные, которые мир отдаёт графике
//! в описании сцены. Графика по ним загружает готовые снимки и рисует стекло, файлов не
//! читает.

use std::sync::Arc;

use glam::Vec3;

use crate::Pane;
use crate::pack::RoomBake;

/// Чем рисовать окно.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    /// Вблизи 25 снимками, вдали коробкой (плавно).
    #[default]
    Auto,
    /// Всегда 25 снимками.
    Views,
    /// Всегда коробкой.
    Box,
}

/// Одно окно кадра.
#[derive(Clone, Debug)]
pub struct InteriorDraw {
    /// Середина стекла в мире.
    pub center: Vec3,
    /// Единичные «вправо» и «вверх» по стеклу снаружи; вглубь — `up × right`.
    pub right: Vec3,
    pub up: Vec3,
    /// Комната (ширина, высота, глубина) и проём окна на её передней стене.
    pub size: Vec3,
    pub pane: Pane,
    pub method: Method,
    /// Яркость комнаты: 1 — свет горит.
    pub light: f32,
    /// Комната отражена слева направо.
    pub mirror: bool,
    /// Штора сверху: доля высоты окна.
    pub blinds: f32,
    /// Снимки комнаты; `None` — ещё снимаются (окно пока не рисуется).
    pub bake: Option<Arc<RoomBake>>,
}

impl InteriorDraw {
    /// Окно меньше стены (квартира): у стекла рама с переплётом посередине.
    pub fn framed(&self) -> bool {
        self.pane.size.x < 0.8 * self.size.x
    }
}
