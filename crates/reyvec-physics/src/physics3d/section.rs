//! Сечение мира 3D плоскостью листа (шаг С.3, `docs/world-merge.md`).
//!
//! Лист — плоский уровень, поставленный в объём ([`Sheet`]). Всё твёрдое объёма, что
//! пересекает его плоскость, становится для мира листа плоскими формами в единицах листа:
//! герой 2D стоит на них, как на плитках.
//!
//! - Шар режется точно: круг.
//! - Пол-плоскость (`Plane`) даёт пол-плоскость листа: большой прямоугольник под линией.
//! - Выпуклое (коробка, цилиндр, капсула, выпуклая оболочка) режется по своей сетке
//!   треугольников: точки пересечения рёбер с плоскостью, их выпуклая оболочка —
//!   выпуклый многоугольник. Коробка так режется точно, цилиндр и капсула — по 32 граням.
//! - Сетка и карта высот (не выпуклое) режутся треугольник за треугольником в отрезки:
//!   ломаная. Герой стоит на её отрезках; внутрь сетки, если уже попал, она не держит.
//!
//! Неподвижное режется один раз ([`Physics3D::section_still`]); заново — только когда
//! неподвижный мир поменялся ([`Physics3D::still_version`], правка земли). Подвижное —
//! каждый шаг ([`Physics3D::section_moving`]), только тела, чей описанный прямоугольник
//! пересекает лист.

use glam::{Vec2, Vec3};
use rapier2d::parry::math::Vector as V2;
use rapier2d::parry::shape::SharedShape as Shape2;
use rapier3d::parry::shape::{Shape, TypedShape};
use rapier3d::prelude::*;
use reyvec_frame::Sheet;

use super::{BodyId3, Physics3D};

/// Пол-плоскость объёма в листе — прямоугольник с такой половиной стороны (единицы
/// листа): дальше края уровня не бывает.
const HALF_PLANE: f32 = 500.0;
/// Граней у круга цилиндра и капсулы при сечении.
const ROUND_SIDES: u32 = 32;
/// Тоньше этого (единицы листа) сечение не считается: лист чиркнул по краю.
const THIN: f32 = 1e-4;
/// Частей у одной формы (составной) не больше: номер части — младшие биты ключа.
const PART_BITS: u32 = 12;

/// Кусок сечения: плоская форма в единицах листа.
#[derive(Clone)]
pub struct SectionPiece {
    /// Постоянный номер куска: форма объёма и часть в ней. По нему мир листа узнаёт тот
    /// же кусок на следующем шаге (на сколько сдвинулся).
    pub key: u64,
    /// Форма вокруг `at`, без поворота.
    pub shape: Shape2,
    /// Где середина формы на листе.
    pub at: [f64; 2],
    /// Тело объёма, если кусок от подвижного тела.
    pub body: Option<BodyId3>,
    /// Тело можно толкать (динамическое, не дверь).
    pub pushable: bool,
}

/// Какие формы резать.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    Still,
    Moving,
}

impl Physics3D {
    /// Сечение неподвижного мира листом.
    pub fn section_still(&self, sheet: &Sheet) -> Vec<SectionPiece> {
        self.section(sheet, Which::Still)
    }

    /// Сечение подвижных тел и тел логики (дверей) листом на этот шаг.
    pub fn section_moving(&self, sheet: &Sheet) -> Vec<SectionPiece> {
        self.section(sheet, Which::Moving)
    }

    /// Меняется, когда меняется неподвижный мир: тогда его сечение надо резать заново.
    pub fn still_version(&self) -> u64 {
        self.still_version
    }

    fn section(&self, sheet: &Sheet, which: Which) -> Vec<SectionPiece> {
        // Лист со сгибами (С.7) режет объём по кускам: каждый ровный кусок — своей
        // плоскостью, и от сечения остаётся только то, что лежит на его отрезке X.
        let parts = sheet.parts();
        let cuts: Vec<Cut> = parts.iter().map(Cut::new).collect();
        let mut out = Vec::new();
        let walkers: Vec<RigidBodyHandle> = self.walkers.iter().flatten().map(|w| w.body).collect();
        for (h, c) in self.colliders.iter() {
            if c.is_sensor() {
                continue;
            }
            let parent = c.parent().and_then(|p| self.bodies.get(p).map(|b| (p, b)));
            // Убранное скриптом (С.6) листу не опора.
            if parent.is_some_and(|(_, b)| !b.is_enabled()) {
                continue;
            }
            let still = parent.is_none_or(|(_, b)| b.is_fixed());
            if still != (which == Which::Still) {
                continue;
            }
            if parent.is_some_and(|(p, _)| walkers.contains(&p) || self.plates.contains(&p)) {
                continue;
            }
            let aabb = c.compute_aabb();
            let (index, _) = h.into_raw_parts();
            let mut part = 0u64;
            let mut shapes = Vec::new();
            for cut in &cuts {
                if cut.crosses(&aabb) {
                    cut.shape(c.shape(), c.position(), &mut shapes);
                } else if cuts.len() > 1 {
                    // Номера частей у кусков листа не сдвигаются, когда тело уходит с
                    // одного куска на другой: под каждый кусок — запас номеров.
                    shapes.push(None);
                }
                if cuts.len() > 1 {
                    let room = (shapes.len() / PART_ROOM + 1) * PART_ROOM;
                    shapes.resize(room, None);
                }
            }
            for shape in shapes {
                if part >= 1 << PART_BITS {
                    break;
                }
                let Some((shape, at)) = shape else { continue };
                out.push(SectionPiece {
                    key: (u64::from(index) << PART_BITS) | part,
                    shape,
                    at,
                    body: (which == Which::Moving)
                        .then(|| parent.map(|(p, _)| BodyId3(p)))
                        .flatten(),
                    pushable: parent.is_some_and(|(_, b)| b.is_dynamic()),
                });
                part += 1;
            }
        }
        out
    }
}

/// Запас номеров частей на один кусок листа со сгибами.
const PART_ROOM: usize = 64;

/// Плоскость ровного куска листа, его отрезок по X и пересчёт точек.
struct Cut<'a> {
    sheet: &'a Sheet,
    from: f32,
    to: f32,
}

/// Форма сечения и её середина; `None` — часть не задета (номер части всё равно занят,
/// чтобы ключи остальных не сдвигались).
type Cut2 = Option<(Shape2, [f64; 2])>;

impl<'a> Cut<'a> {
    fn new(part: &'a reyvec_frame::SheetPart) -> Self {
        Self {
            sheet: &part.sheet,
            from: part.from,
            to: part.to,
        }
    }

    /// Кусок листа целиком (плоский лист): резать по X нечего.
    fn whole(&self) -> bool {
        self.from == f32::NEG_INFINITY && self.to == f32::INFINITY
    }

    /// Выпуклый многоугольник (точки по кругу) — только то, что на отрезке X куска.
    fn clip(&self, mut points: Vec<Vec2>) -> Vec<Vec2> {
        if self.whole() {
            return points;
        }
        for (edge, keep_right) in [(self.from, true), (self.to, false)] {
            if !edge.is_finite() {
                continue;
            }
            let inside = |p: Vec2| if keep_right { p.x >= edge } else { p.x <= edge };
            let mut next = Vec::with_capacity(points.len() + 2);
            for i in 0..points.len() {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                if inside(a) {
                    next.push(a);
                }
                if inside(a) != inside(b) {
                    let t = (edge - a.x) / (b.x - a.x);
                    next.push(Vec2::new(edge, a.y + (b.y - a.y) * t));
                }
            }
            points = next;
        }
        points
    }

    /// Отрезок — только то, что на отрезке X куска.
    fn clip_segment(&self, a: Vec2, b: Vec2) -> Option<(Vec2, Vec2)> {
        if self.whole() {
            return Some((a, b));
        }
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        let dx = b.x - a.x;
        if dx.abs() < 1e-9 {
            return (a.x >= self.from && a.x <= self.to).then_some((a, b));
        }
        let (ta, tb) = ((self.from - a.x) / dx, (self.to - a.x) / dx);
        t0 = t0.max(ta.min(tb));
        t1 = t1.min(ta.max(tb));
        (t0 < t1).then(|| (a + (b - a) * t0, a + (b - a) * t1))
    }

    /// Точка объёма: место на листе и расстояние до него (м, перед листом — больше нуля).
    fn map(&self, p: Vector) -> (Vec2, f32) {
        self.sheet.to_sheet(Vec3::new(p.x, p.y, p.z))
    }

    /// Пересекает ли лист описанный прямоугольник.
    fn crosses(&self, a: &rapier3d::parry::bounding_volume::Aabb) -> bool {
        let (mut below, mut above) = (false, false);
        let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in 0..8 {
            let p = Vector::new(
                if i & 1 == 0 { a.mins.x } else { a.maxs.x },
                if i & 2 == 0 { a.mins.y } else { a.maxs.y },
                if i & 4 == 0 { a.mins.z } else { a.maxs.z },
            );
            let (at, d) = self.map(p);
            below |= d <= 0.0;
            above |= d >= 0.0;
            left = left.min(at.x);
            right = right.max(at.x);
        }
        below && above && right >= self.from && left <= self.to
    }

    fn shape(&self, s: &dyn Shape, pose: &Pose, out: &mut Vec<Cut2>) {
        match s.as_typed_shape() {
            TypedShape::Ball(b) => out.push(self.ball(pose.translation, b.radius)),
            TypedShape::HalfSpace(hs) => out.push(self.half_space(pose, hs.normal)),
            TypedShape::Compound(c) => {
                for (sub, shape) in c.shapes() {
                    self.shape(shape.as_ref(), &(*pose * *sub), out);
                }
            }
            TypedShape::TriMesh(m) => out.push(self.open(m.triangles(), pose)),
            TypedShape::HeightField(f) => out.push(self.open(f.triangles(), pose)),
            TypedShape::Cuboid(c) => {
                let (v, t) = c.to_trimesh();
                out.push(self.convex(&v, &t, pose));
            }
            TypedShape::Cylinder(c) => {
                let (v, t) = c.to_trimesh(ROUND_SIDES);
                out.push(self.convex(&v, &t, pose));
            }
            TypedShape::Capsule(c) => {
                let (v, t) = c.to_trimesh(ROUND_SIDES, ROUND_SIDES / 2);
                out.push(self.convex(&v, &t, pose));
            }
            TypedShape::Cone(c) => {
                let (v, t) = c.to_trimesh(ROUND_SIDES);
                out.push(self.convex(&v, &t, pose));
            }
            TypedShape::ConvexPolyhedron(c) => {
                let (v, t) = c.to_trimesh();
                out.push(self.convex(&v, &t, pose));
            }
            // Других форм мир 3D не строит (`Shape3D`).
            _ => out.push(None),
        }
    }

    /// Шар: круг радиусом √(r² − d²).
    fn ball(&self, center: Vector, r: f32) -> Cut2 {
        let (at, d) = self.map(center);
        let r2 = r * r - d * d;
        if r2 <= 0.0 {
            return None;
        }
        let radius = r2.sqrt() / self.sheet.scale;
        if radius <= THIN {
            return None;
        }
        if at.x - radius >= self.from && at.x + radius <= self.to {
            return Some((Shape2::ball(radius), [f64::from(at.x), f64::from(at.y)]));
        }
        // Круг на сгибе листа: многоугольником, обрезанным границей куска.
        let round = (0..ROUND_SIDES)
            .map(|i| {
                let a = i as f32 / ROUND_SIDES as f32 * std::f32::consts::TAU;
                at + Vec2::new(a.cos(), a.sin()) * radius
            })
            .collect();
        polygon(self.clip(round))
    }

    /// Пол-плоскость `n · (p − o) ≤ 0`: на листе — линия, твёрдое с одной её стороны.
    fn half_space(&self, pose: &Pose, normal: Vector) -> Cut2 {
        let n = pose.rotation * normal;
        let o = pose.translation;
        // Линейная функция точки листа: f(x, y) = f0 + a·x + b·y; твёрдое — где f ≤ 0.
        let f = |x: f32, y: f32| {
            let p = self.sheet.to_space(Vec2::new(x, y), 0.0);
            n.dot(Vector::new(p.x, p.y, p.z) - o)
        };
        let f0 = f(0.0, 0.0);
        let g = Vec2::new(f(1.0, 0.0) - f0, f(0.0, 1.0) - f0);
        let len = g.length();
        if len < 1e-6 {
            // Лист параллелен плоскости: целиком над ней или под ней. Под ней — ходить
            // негде, не режем.
            return None;
        }
        let up = g / len;
        let on_line = -f0 / len * up;
        let center = on_line - up * HALF_PLANE;
        // Прямоугольник повёрнут так, что его верх — вдоль линии: его ось y смотрит по `up`.
        let angle = up.y.atan2(up.x) - std::f32::consts::FRAC_PI_2;
        let (sin, cos) = angle.sin_cos();
        let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[x, y]| {
            let (x, y) = (x * HALF_PLANE, y * HALF_PLANE);
            V2::new(x * cos - y * sin, x * sin + y * cos)
        });
        if !self.whole() {
            let around = corners
                .iter()
                .map(|c| center + Vec2::new(c.x, c.y))
                .collect();
            return polygon(self.clip(around));
        }
        Shape2::convex_hull(&corners).map(|s| (s, [f64::from(center.x), f64::from(center.y)]))
    }

    /// Выпуклая форма по её сетке: выпуклая оболочка точек, где рёбра режут лист.
    fn convex(&self, vertices: &[Vector], triangles: &[[u32; 3]], pose: &Pose) -> Cut2 {
        let mapped: Vec<(Vec2, f32)> = vertices
            .iter()
            .map(|v| self.map(pose.transform_point(*v)))
            .collect();
        let mut points = Vec::new();
        for t in triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                if let Some(p) = crossing(mapped[a as usize], mapped[b as usize]) {
                    points.push(p);
                }
            }
        }
        if self.whole() {
            return polygon(points);
        }
        polygon(self.clip(around(points)))
    }

    /// Не выпуклое (сетка, карта высот): отрезки там, где треугольники режут лист, —
    /// ломаная вокруг её середины.
    fn open(
        &self,
        triangles: impl Iterator<Item = rapier3d::parry::shape::Triangle>,
        pose: &Pose,
    ) -> Cut2 {
        let mut points: Vec<Vec2> = Vec::new();
        for t in triangles {
            let m = [t.a, t.b, t.c].map(|v| self.map(pose.transform_point(v)));
            let cuts: Vec<Vec2> = [(0, 1), (1, 2), (2, 0)]
                .iter()
                .filter_map(|&(i, j)| crossing(m[i], m[j]))
                .collect();
            if let [a, b, ..] = cuts[..]
                && let Some((a, b)) = self.clip_segment(a, b)
                && (a - b).length() > THIN
            {
                points.push(a);
                points.push(b);
            }
        }
        if points.is_empty() {
            return None;
        }
        let center = points.iter().fold(Vec2::ZERO, |s, p| s + *p) / points.len() as f32;
        let vertices: Vec<V2> = points
            .iter()
            .map(|p| V2::new(p.x - center.x, p.y - center.y))
            .collect();
        let indices = (0..vertices.len() as u32 / 2)
            .map(|i| [2 * i, 2 * i + 1])
            .collect();
        Some((
            Shape2::polyline(vertices, Some(indices)),
            [f64::from(center.x), f64::from(center.y)],
        ))
    }
}

/// Где ребро между точками (место на листе, расстояние) пересекает лист.
fn crossing((pa, da): (Vec2, f32), (pb, db): (Vec2, f32)) -> Option<Vec2> {
    if (da < 0.0) == (db < 0.0) {
        return (da == 0.0).then_some(pa);
    }
    let t = da / (da - db);
    Some(pa + (pb - pa) * t)
}

/// Точки выпуклого многоугольника по кругу (выпуклая оболочка, против часовой).
fn around(mut points: Vec<Vec2>) -> Vec<Vec2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup_by(|a, b| (*a - *b).length() < 1e-7);
    if points.len() < 3 {
        return points;
    }
    let turn = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    let mut hull: Vec<Vec2> = Vec::with_capacity(points.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let walk: Box<dyn Iterator<Item = &Vec2>> = if pass == 0 {
            Box::new(points.iter())
        } else {
            Box::new(points.iter().rev())
        };
        for &p in walk {
            while hull.len() >= start + 2
                && turn(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

/// Выпуклый многоугольник из точек вокруг его середины.
fn polygon(points: Vec<Vec2>) -> Cut2 {
    if points.len() < 3 {
        return None;
    }
    let (min, max) = points.iter().fold((points[0], points[0]), |(lo, hi), p| {
        (lo.min(*p), hi.max(*p))
    });
    if (max - min).min_element() <= THIN {
        return None;
    }
    let center = (min + max) * 0.5;
    let local: Vec<V2> = points
        .iter()
        .map(|p| V2::new(p.x - center.x, p.y - center.y))
        .collect();
    Shape2::convex_hull(&local).map(|s| (s, [f64::from(center.x), f64::from(center.y)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics3d::{Body3D, Shape3D};
    use rapier2d::parry::math::Pose as Pose2;

    const NO_TURN: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    /// Твёрдое ли сечение в точке листа.
    fn solid(pieces: &[SectionPiece], x: f32, y: f32) -> bool {
        pieces.iter().any(|p| {
            let pose = Pose2::from_translation(V2::new(p.at[0] as f32, p.at[1] as f32));
            p.shape.contains_point(&pose, V2::new(x, y))
        })
    }

    fn floor() -> Physics3D {
        let mut w = Physics3D::new(9.81);
        w.add_fixed(
            &Shape3D::Plane {
                normal: [0.0, 1.0, 0.0],
                offset: 0.0,
            },
            [0.0; 3],
            NO_TURN,
        )
        .unwrap();
        w
    }

    #[test]
    fn the_floor_of_the_volume_is_the_floor_of_the_sheet() {
        let w = floor();
        let cut = w.section_still(&Sheet::default());
        assert_eq!(cut.len(), 1);
        assert!(solid(&cut, 0.0, -0.01));
        assert!(solid(&cut, 30.0, -5.0));
        assert!(!solid(&cut, 0.0, 0.01));
        assert!(!solid(&cut, -30.0, 2.0));
    }

    #[test]
    fn a_box_is_cut_exactly_and_a_ball_into_a_circle() {
        let mut w = floor();
        // Коробка 1 м на полу в x = 2 м: на листе (масштаб 4) — квадрат 0,25 от x = 0,375.
        w.add_fixed(
            &Shape3D::Cuboid { half: [0.5; 3] },
            [2.0, 0.5, 0.0],
            NO_TURN,
        )
        .unwrap();
        // Шар радиусом 0,5 м, лист проходит в 0,3 м от его середины: круг 0,4 м.
        w.add_fixed(&Shape3D::Ball { r: 0.5 }, [-2.0, 1.0, 0.3], NO_TURN)
            .unwrap();
        // Коробка за листом не задета.
        w.add_fixed(
            &Shape3D::Cuboid { half: [0.5; 3] },
            [0.0, 2.0, -3.0],
            NO_TURN,
        )
        .unwrap();
        let cut = w.section_still(&Sheet::default());
        assert_eq!(cut.len(), 3, "пол, коробка, шар");
        assert!(solid(&cut, 0.38, 0.24));
        assert!(solid(&cut, 0.62, 0.01));
        assert!(!solid(&cut, 0.37, 0.1));
        assert!(!solid(&cut, 0.5, 0.26));
        // Круг: середина (−0,5; 0,25), радиус 0,1.
        assert!(solid(&cut, -0.5, 0.25 + 0.099));
        assert!(!solid(&cut, -0.5, 0.25 + 0.101));
        assert!(!solid(&cut, 0.0, 0.5), "коробки за листом нет");
    }

    #[test]
    fn a_turned_sheet_cuts_the_volume_along_its_own_line() {
        let mut w = floor();
        // Длинная стена вдоль Z: лист, повёрнутый на 90° вокруг Y, идёт вдоль неё.
        w.add_fixed(
            &Shape3D::Cuboid {
                half: [0.5, 1.0, 4.0],
            },
            [0.0, 1.0, 0.0],
            NO_TURN,
        )
        .unwrap();
        let sheet = Sheet {
            turn: [0.0, 90.0, 0.0],
            ..Sheet::default()
        };
        let cut = w.section_still(&sheet);
        // Вправо по листу — вглубь объёма (−Z): стена 8 м = 2 единицы листа.
        assert!(solid(&cut, -0.99, 0.4));
        assert!(solid(&cut, 0.99, 0.4));
        assert!(!solid(&cut, 1.01, 0.4));
    }

    /// С.7: лист со сгибом режет объём по кускам. Пол — опора на обоих кусках, коробка
    /// за углом видна только после сгиба, коробка на продолжении первого куска — нет.
    #[test]
    fn a_bent_sheet_cuts_the_volume_piece_by_piece() {
        let mut w = floor();
        // Лист идёт вдоль X, на отметке 1 (4 м) поворачивает на 90° от зрителя: вдоль −Z.
        let sheet = Sheet {
            bends: vec![reyvec_frame::Bend {
                at: 1.0,
                turn: 90.0,
            }],
            ..Sheet::default()
        };
        // Коробка 1 м за углом: x = 4 м, z = −6 м → отметка листа 1 + 6/4 = 2,5.
        w.add_fixed(
            &Shape3D::Cuboid { half: [0.5; 3] },
            [4.0, 0.5, -6.0],
            NO_TURN,
        )
        .unwrap();
        // Коробка на продолжении первого куска (x = 10 м, отметка была бы 2,5): листа там нет.
        w.add_fixed(
            &Shape3D::Cuboid { half: [0.5; 3] },
            [10.0, 2.5, 0.0],
            NO_TURN,
        )
        .unwrap();
        // Шар прямо на сгибе: половина на одном куске, половина на другом.
        w.add_fixed(&Shape3D::Ball { r: 0.5 }, [4.0, 3.0, 0.0], NO_TURN)
            .unwrap();
        let cut = w.section_still(&sheet);
        // Пол под обоими кусками, над полом пусто.
        for x in [-3.0, 0.5, 1.5, 4.0] {
            assert!(solid(&cut, x, -0.05), "пол на отметке {x}");
            assert!(!solid(&cut, x, 0.3), "над полом на отметке {x}");
        }
        // Коробка за углом: от 2,375 до 2,625 по листу, высотой 0,25.
        assert!(solid(&cut, 2.5, 0.2));
        assert!(solid(&cut, 2.38, 0.05));
        assert!(!solid(&cut, 2.3, 0.1));
        assert!(!solid(&cut, 2.5, 0.3));
        // Коробки на продолжении первого куска нет (она на высоте 0,5–0,75 листа).
        assert!(!solid(&cut, 2.5, 0.62));
        // Шар на сгибе: по обе стороны от отметки 1 на высоте 0,75.
        assert!(solid(&cut, 0.95, 0.75));
        assert!(solid(&cut, 1.05, 0.75));
        assert!(!solid(&cut, 1.2, 0.75));
        // Ключи кусков не повторяются.
        let mut keys: Vec<u64> = cut.iter().map(|p| p.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), cut.len());
    }

    #[test]
    fn a_height_map_gives_a_line_of_heights() {
        let mut w = Physics3D::new(9.81);
        // Склон: высота растёт по x от 0 до 2 м на 8 м.
        let heights = (0..3)
            .flat_map(|_| (0..5).map(|i| i as f32 * 0.5))
            .collect();
        w.set_ground(
            0,
            Some(&Shape3D::HeightField {
                heights,
                points: [5, 3],
                size: [8.0, 8.0],
                holes: Vec::new(),
            }),
            [0.0; 3],
        )
        .unwrap();
        let cut = w.section_still(&Sheet::default());
        assert_eq!(cut.len(), 1);
        let p = &cut[0];
        let pose = Pose2::from_translation(V2::new(p.at[0] as f32, p.at[1] as f32));
        // Середина листа x = 0 — высота 1 м = 0,25 единицы.
        let at = V2::new(0.0, 0.25);
        let d = p.shape.distance_to_point(&pose, at, true);
        assert!(d < 1e-3, "ломаная проходит по высоте земли: {d}");
        let d = p.shape.distance_to_point(&pose, V2::new(0.0, 0.5), true);
        assert!(d > 0.2);
    }

    #[test]
    fn moving_bodies_are_cut_every_step_with_their_body() {
        let mut w = floor();
        let ball = w
            .add_body(
                &Body3D::new(Shape3D::Ball { r: 0.4 }),
                [0.0, 0.4, 0.0],
                NO_TURN,
            )
            .unwrap();
        assert!(
            w.section_still(&Sheet::default()).len() == 1,
            "тело — не неподвижное"
        );
        let moving = w.section_moving(&Sheet::default());
        assert_eq!(moving.len(), 1);
        assert_eq!(moving[0].body, Some(ball));
        assert!(moving[0].pushable);
        let version = w.still_version();
        for _ in 0..30 {
            w.step();
        }
        assert_eq!(w.still_version(), version);
    }
}

#[cfg(test)]
mod plate_tests {
    use crate::physics3d::{Body3D, Physics3D, Shape3D};

    #[test]
    fn a_box_lies_on_a_plate() {
        let mut w = Physics3D::new(9.81);
        let rot = [0.0, 0.0, 0.0, 1.0];
        w.add_fixed(
            &Shape3D::Plane {
                normal: [0.0, 1.0, 0.0],
                offset: 0.0,
            },
            [0.0; 3],
            rot,
        )
        .unwrap();
        let plate = w.add_plate([0.31, 0.59, 0.3], [-1.0, 0.56, 0.0], rot);
        let b = w
            .add_body(
                &Body3D::new(Shape3D::Cuboid { half: [0.4; 3] }),
                [-1.0, 3.0, 0.0],
                rot,
            )
            .unwrap();
        for _ in 0..180 {
            w.move_kinematic_turned(plate, [-1.0, 0.56, 0.0], rot);
            w.advance(1.0 / 60.0);
        }
        let (at, _) = w.place(b).unwrap();
        assert!(at[1] > 1.4, "ящик не на пластине: {at:?}");
    }
}
