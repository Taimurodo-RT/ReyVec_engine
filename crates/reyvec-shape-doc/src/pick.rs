//! Выбор щелчком (С.2а): луч из камеры до поверхности стопки на процессоре и правка,
//! которая эту поверхность образует.
//!
//! Чья поверхность: стопка складывается слева направо, и у каждой точки есть «хозяин» —
//! правка, чьё расстояние победило последним. Добавление побеждает, если его форма ближе
//! накопленного, вырезание — если вырез глубже, «оставить общее» — если его форма дальше.
//! В плавном шве это правка с весом больше половины (у `op_union` вес нового — `h < 0.5`
//! ровно там, где его расстояние меньше накопленного).

use glam::Vec3;
use reyvec_sdf::shape3d::{op_intersect, op_subtract, op_union};
use reyvec_sdf::{Edit, EditOp, Shape3};

/// Где луч встретил поверхность.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub point: Vec3,
    /// Наружу, длины 1.
    pub normal: Vec3,
    /// Путь по лучу от начала.
    pub t: f32,
    /// Правка, которая образует поверхность в этой точке.
    pub id: u32,
}

/// Правки, которые участвуют в поле: видимые, начиная с первого добавления (как
/// `Shape3::Stack`).
fn live(edits: &[Edit]) -> impl Iterator<Item = &Edit> {
    edits
        .iter()
        .filter(|e| !e.hidden)
        .skip_while(|e| e.op != EditOp::Add)
}

/// Расстояние до стопки и хозяин точки. Пустая стопка — `None`.
pub fn distance_and_owner(edits: &[Edit], p: Vec3) -> Option<(f32, u32)> {
    let mut it = live(edits);
    let first = it.next()?;
    let mut d = first.shape.distance(p);
    let mut owner = first.id;
    for e in it {
        let b = e.shape.distance(p);
        let wins = match e.op {
            EditOp::Add => b < d,
            EditOp::Cut => -b > d,
            EditOp::Keep => b > d,
        };
        if wins {
            owner = e.id;
        }
        d = match e.op {
            EditOp::Add => op_union(d, b, e.smooth),
            EditOp::Cut => op_subtract(d, b, e.smooth),
            EditOp::Keep => op_intersect(d, b, e.smooth),
        };
    }
    Some((d, owner))
}

fn distance(edits: &[Edit], p: Vec3) -> f32 {
    distance_and_owner(edits, p).map_or(f32::MAX, |(d, _)| d)
}

/// Нормаль поверхности по разностям расстояний (тетраэдром, 4 вызова).
pub fn normal(edits: &[Edit], p: Vec3, eps: f32) -> Vec3 {
    let k = [
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::new(1.0, 1.0, 1.0),
    ];
    let n: Vec3 = k.iter().map(|&k| k * distance(edits, p + k * eps)).sum();
    n.try_normalize().unwrap_or(Vec3::Y)
}

/// Отрезок луча внутри коробки `lo..hi` (с запасом `pad`): от и до.
fn clip(origin: Vec3, dir: Vec3, lo: Vec3, hi: Vec3, pad: f32) -> Option<(f32, f32)> {
    let inv = dir.recip();
    let a = (lo - Vec3::splat(pad) - origin) * inv;
    let b = (hi + Vec3::splat(pad) - origin) * inv;
    let near = a.min(b).max_element().max(0.0);
    let far = a.max(b).min_element();
    (near <= far).then_some((near, far))
}

/// Луч `origin` + t·`dir` (`dir` длины 1) до поверхности стопки, не дальше `max_t`.
/// Шаги по расстоянию (поле стопки не круче 1), внутри коробки границ.
pub fn ray(edits: &[Edit], origin: Vec3, dir: Vec3, max_t: f32) -> Option<Hit> {
    let shape = Shape3::Stack {
        edits: edits.to_vec(),
    };
    let (lo, hi) = shape.bounds_box()?;
    let size = (hi - lo).max_element().max(1e-3);
    let (mut t, far) = clip(origin, dir, lo, hi, size * 0.01)?;
    let far = far.min(max_t);
    for _ in 0..1024 {
        if t > far {
            return None;
        }
        let p = origin + dir * t;
        let (d, id) = distance_and_owner(edits, p)?;
        let eps = size * 2e-5 + t * 1e-5;
        if d < eps {
            return Some(Hit {
                point: p,
                normal: normal(edits, p, size * 1e-4),
                t,
                id,
            });
        }
        t += d.max(eps * 0.5);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack() -> Vec<Edit> {
        let mut base = Edit::add(Shape3::Sphere { radius: 0.5 });
        base.id = 1;
        let mut bump = Edit::with(
            EditOp::Add,
            0.05,
            Shape3::Sphere { radius: 0.2 }.placed([0.5, 0.0, 0.0], [0.0; 3]),
        );
        bump.id = 2;
        let mut hole = Edit::with(
            EditOp::Cut,
            0.0,
            Shape3::Cylinder {
                height: 2.0,
                radius: 0.1,
                round: 0.0,
            },
        );
        hole.id = 3;
        vec![base, bump, hole]
    }

    #[test]
    fn ray_finds_the_edit_under_the_cursor() {
        let edits = stack();
        // Сбоку по оси X — в бугорок.
        let hit = ray(&edits, Vec3::new(3.0, 0.0, 0.0), Vec3::NEG_X, 100.0).unwrap();
        assert_eq!(hit.id, 2);
        assert!((hit.point.x - 0.7).abs() < 1e-3, "{:?}", hit.point);
        assert!(hit.normal.dot(Vec3::X) > 0.99);
        // Спереди по Z — в шар.
        let hit = ray(&edits, Vec3::new(0.0, 0.2, 3.0), Vec3::NEG_Z, 100.0).unwrap();
        assert_eq!(hit.id, 1);
        // Сверху по Y в отверстие: стенка выреза.
        let hit = ray(&edits, Vec3::new(0.0, 3.0, 0.0), Vec3::NEG_Y, 100.0);
        assert!(hit.is_none(), "сквозь отверстие луч проходит: {hit:?}");
        let hit = ray(&edits, Vec3::new(0.09, 3.0, 0.0), Vec3::NEG_Y, 100.0);
        assert!(hit.is_none());
        let p = Vec3::new(0.1, 0.3, 0.0);
        assert_eq!(distance_and_owner(&edits, p).unwrap().1, 3);
    }

    #[test]
    fn misses_and_limits() {
        let edits = stack();
        assert!(ray(&edits, Vec3::new(3.0, 2.0, 0.0), Vec3::NEG_X, 100.0).is_none());
        assert!(ray(&edits, Vec3::new(3.0, 0.0, 0.0), Vec3::NEG_X, 1.0).is_none());
        assert!(ray(&[], Vec3::ZERO, Vec3::X, 10.0).is_none());
        // Спрятанный бугорок не ловится.
        let mut hidden = stack();
        hidden[1].hidden = true;
        let hit = ray(&hidden, Vec3::new(3.0, 0.0, 0.0), Vec3::NEG_X, 100.0).unwrap();
        assert_eq!(hit.id, 1);
    }

    #[test]
    fn distance_matches_the_stack() {
        let edits = stack();
        let shape = Shape3::Stack {
            edits: edits.clone(),
        };
        for i in 0..200 {
            let a = i as f32 * 0.37;
            let p = Vec3::new(a.sin(), (a * 1.3).cos() * 0.8, (a * 0.7).sin() * 0.6);
            let (d, _) = distance_and_owner(&edits, p).unwrap();
            assert!((d - shape.distance(p)).abs() < 1e-6);
        }
    }

    #[test]
    fn ray_works_on_every_repo_model() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/models");
        for dir in ["кузница", "склад", "завод"] {
            for entry in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
                if entry.path().extension().is_none_or(|e| e != "rshape") {
                    continue;
                }
                let text = std::fs::read_to_string(entry.path()).unwrap();
                let doc = crate::ShapeDoc::parse(&text).unwrap();
                let (lo, hi) = doc.shape().bounds_box().unwrap();
                let mid = (lo + hi) * 0.5;
                let from = mid + Vec3::new(0.3, 0.4, 1.0).normalize() * (hi - lo).length() * 2.0;
                let dir = (mid - from).normalize();
                // Луч в середину коробки может пройти в пустоту (стеллаж); если попал — точка
                // на поверхности и хозяин — настоящая правка.
                if let Some(hit) = ray(doc.edits(), from, dir, 1000.0) {
                    let d = doc.shape().distance(hit.point);
                    assert!(d.abs() < 1e-3, "{}: {d}", entry.path().display());
                    assert!(doc.index_of(hit.id).is_some());
                }
            }
        }
    }
}
