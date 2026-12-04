//! Физика движка ReyVec (шаг Д.5, `docs/engine-modules.md`): служба, которая не знает
//! ни героя, ни боя, ни анимации. Их собирает поверх неё `reyvec-game`.
//!
//! - [`space`]: пространство столкновений уровня на `rapier2d::parry`: лучи, сдвиги
//!   формой, поверхности, слои.
//! - [`obstacle`], [`form`]: препятствия уровня и формы тел.
//! - [`physics`]: твёрдые тела 2D на `rapier2d` (6.10): ящики, мяч, обломки, суставы,
//!   мягкие тела, руки, касания.
//! - [`physics3d`]: твёрдые тела 3D на `rapier3d` (9.15).
//! - [`debug_view`]: отладочный показ физики линиями.
//! - [`Aabb`], [`Collider`]: прямоугольник и твёрдое уровня из договора `reyvec-frame`.

pub mod debug_view;
pub mod form;
pub mod obstacle;
pub mod physics;
pub mod physics3d;
pub mod space;

pub use form::Form;
pub use obstacle::{Obstacle, ObstacleShape};
pub use rapier2d;
pub use rapier2d::parry::shape::SharedShape;
pub use rapier3d;
pub use reyvec_frame::{Aabb, Collider};
pub use space::{Filter, Hit, Space, Surface, layer};

/// Запас при сравнении краёв: стоящий вплотную персонаж не считается вошедшим в стену.
pub const EPS: f64 = 1e-7;
