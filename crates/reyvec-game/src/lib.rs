//! Игровые системы 2D (этап 6).
//!
//! Здесь только расчёты без видеокарты и без окна, поэтому всё проверяется тестами:
//!
//! - [`input`]: действия игрока (бег, прыжок) от клавиатуры. Окно пишет нажатия, поток
//!   логики читает их на каждом шаге и не теряет короткие нажатия между шагами.
//! - [`controller`]: свой контроллер персонажа платформера (не физический движок):
//!   разгон и торможение, прыжок заданной высоты, «время койота», запоминание нажатия
//!   прыжка, высота прыжка по длине нажатия; платформы, сквозь которые прыгаешь снизу,
//!   движущиеся платформы, рывок, скольжение по стене и прыжок от неё (6.2), склоны,
//!   ступеньки и вис на краю (6.4).
//! - [`combat`]: удар героя с хитбоксом, манекены, которых отбрасывает, стоп-кадр и
//!   тряска при попадании (6.5).
//! - [`anim`]: анимация героя из костей (6.8): позы по состоянию тела и удара, плавные
//!   переходы, события анимации (шаг ноги — звук и пыль).
//! - [`physics`]: твёрдые тела на `rapier2d` (6.10): ящики, мяч, обломки; герой и
//!   враги для физики — кинематические тела, которые расталкивают ящики.
//! - [`Aabb`]: прямоугольник столкновений. Персонаж движется по осям по очереди и
//!   останавливается ровно у ближайшей стены на пути, поэтому не проскакивает тонкие
//!   стены даже на большой скорости.

pub mod anim;
pub mod combat;
pub mod controller;
pub mod debug_view;
pub mod form;
pub mod input;
pub mod obstacle;
pub mod physics;
pub mod physics3d;
pub mod space;

pub use anim::{Animator, BonePose, Clip, Pose, Rig};
pub use combat::{AttackTuning, Dummy, Fighter, Health, Hurt};
pub use controller::{Body, Collider, Intent, StepEvents, Swim, Tuning};
pub use form::Form;
pub use input::{Action, GAME_ACTIONS, InputFrame, InputReader, InputShared};
pub use obstacle::{Obstacle, ObstacleShape};
pub use rapier2d::parry::shape::SharedShape;
pub use space::{Filter, Hit, Space, Surface, layer};

pub use reyvec_frame::Aabb;

/// Запас при сравнении краёв: стоящий вплотную персонаж не считается вошедшим в стену.
pub(crate) const EPS: f64 = 1e-7;
