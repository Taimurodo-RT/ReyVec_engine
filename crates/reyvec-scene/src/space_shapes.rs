//! Форма столкновения из формы предмета сцены «3D» (9.15): простые части, сетка или
//! выпуклая оболочка. Вынесено из `space_physics.rs` (шаг С.1в, `docs/world-merge.md`).

use glam::{EulerRot, Mat3, Quat, Vec3};
use reyvec_game::physics3d::Shape3D;
use reyvec_sdf::Shape3;
use reyvec_sdf::shape_mesh::mesh_program;
use reyvec_space::space_file::ObjectEntry;

use super::{COLLISION_MESH, HULL_POINTS};

/// Поворот `turn` (градусы вокруг X, Y, Z, как у формы: сначала X, потом Y, потом Z).
pub(super) fn quat(turn: [f32; 3]) -> Quat {
    let [x, y, z] = turn.map(f32::to_radians);
    Quat::from_euler(EulerRot::ZYX, z, y, x)
}

/// Обратно: кватернион в градусы `turn`.
pub(super) fn turn_of(q: Quat) -> [f32; 3] {
    let (z, y, x) = q.to_euler(EulerRot::ZYX);
    [x.to_degrees(), y.to_degrees(), z.to_degrees()]
}

pub(super) fn xyzw(q: Quat) -> [f32; 4] {
    [q.x, q.y, q.z, q.w]
}

/// Больше простых частей на предмет не раскладываем: дальше — сетка.
pub(super) const MAX_PIECES: usize = 256;

/// Форма предмета, разложенная на простые формы физики: форма, где она внутри предмета
/// и как повёрнута. `None` — в дереве есть то, что так не раскладывается (вычитание,
/// плавное слияние, выдавливание…): тогда берётся сетка. Ровный масштаб (`Move` со
/// `scale`) умножает размеры частей, конус — выпуклая оболочка двух колец (Ур.11:
/// сотня елей растительности — сотня простых тел, а не сотня сеток).
///
/// Зеркало (`Mirror`) отражает части: шар, коробка, цилиндр и капсула симметричны,
/// поэтому отражённая часть — та же форма в отражённом месте с поворотом без отражения.
/// Тор (обруч бочки) — цилиндр шириной в его внешний радиус и высотой в толщину.
pub(super) fn pieces(shape: &Shape3) -> Option<Vec<(Shape3D, Vec3, Quat)>> {
    fn walk(s: &Shape3, m: Mat3, at: Vec3, k: f32, out: &mut Vec<(Shape3D, Vec3, Quat)>) -> bool {
        if out.len() > MAX_PIECES {
            return false;
        }
        let leaf = match s {
            Shape3::Paint { shape, .. } => return walk(shape, m, at, k, out),
            Shape3::Move {
                at: a,
                turn,
                scale,
                shape,
            } => {
                if !(*scale > 1e-4 && scale.is_finite()) {
                    return false;
                }
                let r = reyvec_sdf::shape3d::rotation(*turn);
                return walk(shape, m * r, at + m * (Vec3::from(*a) * k), k * scale, out);
            }
            Shape3::Union { shapes, smooth } if *smooth == 0.0 => {
                return shapes.iter().all(|c| walk(c, m, at, k, out));
            }
            Shape3::Mirror {
                axis,
                smooth,
                shape,
            } if *smooth == 0.0 => {
                let flip = Mat3::from_cols(
                    axis.reflect(Vec3::X),
                    axis.reflect(Vec3::Y),
                    axis.reflect(Vec3::Z),
                );
                return walk(shape, m, at, k, out) && walk(shape, m * flip, at, k, out);
            }
            Shape3::Repeat {
                count,
                step,
                smooth,
                shape,
            } if *smooth == 0.0 => {
                return (0..*count).all(|i| {
                    walk(
                        shape,
                        m,
                        at + m * (Vec3::from(*step) * (i as f32 * k)),
                        k,
                        out,
                    )
                });
            }
            Shape3::Sphere { radius } => Shape3D::Ball { r: radius * k },
            Shape3::Box { size, .. } => Shape3D::Cuboid {
                half: size.map(|v| v * 0.5 * k),
            },
            Shape3::Cylinder { height, radius, .. } => Shape3D::Cylinder {
                half_height: height * 0.5 * k,
                r: radius * k,
            },
            Shape3::Capsule { height, radius } => Shape3D::Capsule {
                half_height: height * 0.5 * k,
                r: radius * k,
            },
            Shape3::Torus { radius, thickness } => Shape3D::Cylinder {
                half_height: thickness * k,
                r: (radius + thickness) * k,
            },
            Shape3::Cone {
                height,
                bottom,
                top,
                ..
            } => {
                let h = height * 0.5 * k;
                let mut ring = Vec::with_capacity(24);
                for i in 0..12 {
                    let a = i as f32 / 12.0 * std::f32::consts::TAU;
                    let (c, s) = (a.cos(), a.sin());
                    ring.push([c * bottom * k, -h, s * bottom * k]);
                    ring.push([c * top.max(0.01) * k, h, s * top.max(0.01) * k]);
                }
                Shape3D::Convex(ring)
            }
            _ => return false,
        };
        // Отражённая часть: убираем отражение по X — симметричная форма его не заметит.
        let proper = if m.determinant() < 0.0 {
            m * Mat3::from_diagonal(Vec3::new(-1.0, 1.0, 1.0))
        } else {
            m
        };
        out.push((leaf, at, Quat::from_mat3(&proper).normalize()));
        true
    }
    let mut out = Vec::new();
    (walk(shape, Mat3::IDENTITY, Vec3::ZERO, 1.0, &mut out) && !out.is_empty()).then_some(out)
}

/// Сетка формы в её координатах: вершины и треугольники.
pub(super) fn mesh(shape: &Shape3) -> Result<(Vec<Vec3>, Vec<[u32; 3]>), String> {
    let program = reyvec_sdf::shape3d::compile_cpu(shape).map_err(|e| e.to_string())?;
    let m = mesh_program(&program, &COLLISION_MESH)
        .ok_or_else(|| "у формы нет поверхности для сетки столкновений".to_string())?;
    let triangles = m
        .indices
        .chunks_exact(3)
        .map(|t| [t[0], t[1], t[2]])
        .collect();
    Ok((m.positions, triangles))
}

pub(super) fn label(o: &ObjectEntry, i: usize) -> String {
    if o.name.is_empty() {
        format!("предмет {}", i + 1)
    } else {
        format!("предмет «{}»", o.name)
    }
}

/// Форма подвижного тела (или тела логики) из формы предмета: простые части вместе,
/// иначе выпуклая оболочка сетки. Сдвиг и поворот формы в теле.
pub(super) fn body_shape(shape: &Shape3) -> Result<(Shape3D, Vec3, Quat), String> {
    Ok(match pieces(shape) {
        Some(mut p) if p.len() == 1 => p.remove(0),
        Some(p) => (
            Shape3D::Compound(
                p.into_iter()
                    .map(|(s, a, r)| (s, a.to_array(), xyzw(r)))
                    .collect(),
            ),
            Vec3::ZERO,
            Quat::IDENTITY,
        ),
        None => {
            let (points, _) = mesh(shape)?;
            let step = points.len().div_ceil(HULL_POINTS).max(1);
            let hull = points.iter().step_by(step).map(|p| p.to_array()).collect();
            (Shape3D::Convex(hull), Vec3::ZERO, Quat::IDENTITY)
        }
    })
}
