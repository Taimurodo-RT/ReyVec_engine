//! Отладочный показ физики 3D (9.19): формы, шарниры и касания как отрезки.
//!
//! Неподвижный мир 3D — сетки треугольников, и на большой сцене (склад) их рёбер сотни
//! тысяч. Поэтому показ берёт только тела ближе `radius` к глазу и не больше
//! [`MAX_LINES`] отрезков.

use std::cell::Cell;

use rapier3d::prelude::*;

use super::Physics3D;
use crate::debug_view::{DebugKind, DebugLines, Line3, MAX_LINES, body_kind};

struct Backend<'a> {
    bodies: &'a RigidBodySet,
    walkers: Vec<RigidBodyHandle>,
    eye: Vector,
    radius: f32,
    out: DebugLines<Line3>,
    dropped: Cell<usize>,
}

impl Backend<'_> {
    fn kind(&self, o: DebugRenderObject) -> DebugKind {
        match o {
            DebugRenderObject::Collider(_, co) | DebugRenderObject::ColliderAabb(_, co, _) => {
                match co.parent() {
                    Some(h) if self.walkers.contains(&h) => DebugKind::Walker,
                    Some(h) => match self.bodies.get(h) {
                        Some(rb) => body_kind(
                            rb.is_fixed(),
                            rb.is_kinematic(),
                            rb.is_sleeping(),
                            co.is_sensor(),
                        ),
                        None => DebugKind::Fixed,
                    },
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

    /// Тело ближе радиуса к глазу (по его прямоугольнику).
    fn near(&self, co: &Collider) -> bool {
        let aabb = co.compute_aabb();
        let p = self.eye.clamp(aabb.mins, aabb.maxs);
        p.distance(self.eye) <= self.radius
    }
}

impl DebugRenderBackend for Backend<'_> {
    fn filter_object(&self, o: DebugRenderObject) -> bool {
        let keep = match o {
            DebugRenderObject::ContactPair(pair, co, _) => {
                return pair.has_any_active_contact()
                    && self.out.lines.len() < MAX_LINES
                    && self.near(co);
            }
            DebugRenderObject::Collider(_, co) => self.near(co),
            _ => true,
        };
        if !keep || self.out.lines.len() >= MAX_LINES {
            self.dropped.set(self.dropped.get() + 1);
            return false;
        }
        true
    }

    fn draw_line(&mut self, o: DebugRenderObject, a: Vector, b: Vector, _color: DebugColor) {
        let kind = self.kind(o);
        self.out.lines.push(Line3 {
            a: a.to_array(),
            b: b.to_array(),
            kind,
        });
    }
}

impl Physics3D {
    /// Отрезки для отладочного показа (9.19): формы тел ближе `radius` метров к `eye`,
    /// шарниры, касания (стрелка 0,3 м — куда толкает), человечки. Считается только по
    /// запросу.
    pub fn debug_lines(&self, eye: [f32; 3], radius: f32) -> DebugLines<Line3> {
        let style = DebugRenderStyle {
            contact_normal_length: 0.3,
            subdivisions: 16,
            ..DebugRenderStyle::default()
        };
        let mode =
            DebugRenderMode::COLLIDER_SHAPES | DebugRenderMode::JOINTS | DebugRenderMode::CONTACTS;
        let mut pipeline = DebugRenderPipeline::new(style, mode);
        let mut backend = Backend {
            bodies: &self.bodies,
            walkers: self.walkers.iter().flatten().map(|w| w.body).collect(),
            eye: Vector::from_array(eye),
            radius,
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
