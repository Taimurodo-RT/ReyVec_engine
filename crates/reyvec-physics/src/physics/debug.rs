//! Отладочный показ физики 2D (9.19): формы, сочленения и касания как отрезки.

use std::cell::Cell;

use rapier2d::prelude::*;

use super::Physics;
use crate::debug_view::{DebugKind, DebugLines, Line2, MAX_LINES, body_kind};

/// Собирает отрезки Rapier и раскладывает их по видам.
struct Backend<'a> {
    bodies: &'a RigidBodySet,
    out: DebugLines<Line2>,
    dropped: Cell<usize>,
}

impl Backend<'_> {
    fn kind(&self, o: DebugRenderObject) -> DebugKind {
        match o {
            DebugRenderObject::Collider(_, co) | DebugRenderObject::ColliderAabb(_, co, _) => {
                match co.parent().and_then(|h| self.bodies.get(h)) {
                    Some(rb) => body_kind(
                        rb.is_fixed(),
                        rb.is_kinematic(),
                        rb.is_sleeping(),
                        co.is_sensor(),
                    ),
                    None => body_kind(true, false, false, co.is_sensor()),
                }
            }
            DebugRenderObject::RigidBody(_, rb) => {
                body_kind(rb.is_fixed(), rb.is_kinematic(), rb.is_sleeping(), false)
            }
            DebugRenderObject::ImpulseJoint(..) | DebugRenderObject::MultibodyJoint(..) => {
                DebugKind::Joint
            }
            DebugRenderObject::ContactPair(..) => DebugKind::Contact,
            DebugRenderObject::SoftBody(..) => DebugKind::Moving,
        }
    }
}

impl DebugRenderBackend for Backend<'_> {
    fn filter_object(&self, o: DebugRenderObject) -> bool {
        if self.out.lines.len() >= MAX_LINES {
            if !matches!(o, DebugRenderObject::ContactPair(..)) {
                self.dropped.set(self.dropped.get() + 1);
            }
            return false;
        }
        match o {
            // Пары, которые только близко, но не касаются, не показываем.
            DebugRenderObject::ContactPair(pair, ..) => pair.has_any_active_contact(),
            _ => true,
        }
    }

    fn draw_line(&mut self, o: DebugRenderObject, a: Vector, b: Vector, _color: DebugColor) {
        let kind = self.kind(o);
        self.out.lines.push(Line2 {
            a: [a.x, a.y],
            b: [b.x, b.y],
            kind,
        });
    }
}

impl Physics {
    /// Отрезки для отладочного показа (9.19): формы всех тел и уровня, сочленения,
    /// касания (стрелка длины `contact_len` — куда толкает), мягкие тела. Считается
    /// только по запросу.
    pub fn debug_lines(&self, contact_len: f32) -> DebugLines<Line2> {
        let style = DebugRenderStyle {
            contact_normal_length: contact_len,
            subdivisions: 16,
            ..DebugRenderStyle::default()
        };
        let mode = DebugRenderMode::COLLIDER_SHAPES
            | DebugRenderMode::JOINTS
            | DebugRenderMode::CONTACTS
            | DebugRenderMode::SOFT_BODIES;
        let mut pipeline = DebugRenderPipeline::new(style, mode);
        let mut backend = Backend {
            bodies: &self.bodies,
            out: DebugLines::default(),
            dropped: Cell::new(0),
        };
        pipeline.render(
            &mut backend,
            &self.bodies,
            &self.colliders,
            &self.impulse_joints,
            &self.multibody_joints,
            &self.narrow,
            &self.soft_bodies,
        );
        let mut out = backend.out;
        out.dropped = backend.dropped.get();
        out
    }
}
