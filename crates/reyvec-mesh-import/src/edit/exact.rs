//! Точные вырезы и сложения прямо по треугольникам (библиотека Crater, MIT): фигура
//! режет сетку, нетронутые треугольники остаются как были, новые ложатся точно по
//! фигуре. Так в 10–80 раз быстрее пути через объём и без сглаживания мелких деталей
//! (замер 2026-12-27, `docs/guide/16-isoclay.md`).
//!
//! Чистый ответ Crater обещает только для замкнутой сетки без самопересечений. Поэтому
//! модель сперва склеивается по швам (вершины на одном месте — одна вершина), отдельные
//! куски сливаются в одно тело, и если на входе или на выходе нашлась дыра, ответа нет:
//! правка идёт прежним путём через объём. Человек разницы не видит.

use std::collections::HashMap;

use crater::{
    BooleanOperand, BooleanOperation, BooleanRequest, ComponentConnectivity, Engine, Mesh,
};
use glam::Vec3;

use super::volume::{Cut, Figure};

/// Больше кусков по отдельности не сливаем: каждый — отдельный проход.
const MAX_PIECES: usize = 64;
/// Сколько делений у шара и цилиндра по кругу.
const ROUND: u32 = 64;

/// Треугольники после всех вырезов и у каждого — номер треугольника исходной модели,
/// из которого он вырезан (нет номера — он с поверхности фигуры).
pub(super) type Exact = (Vec<[Vec3; 3]>, Vec<Option<usize>>);

/// Точный ответ или `None`, если модель для этого не годится (тогда — через объём).
pub(super) fn exact_cuts(corners: &[[Vec3; 3]], cuts: &[Cut]) -> Option<Exact> {
    if cuts.is_empty() {
        return None;
    }
    let corners = corners.to_vec();
    let cuts = cuts.to_vec();
    // Сторонняя библиотека в редких случаях падает: тогда просто идём через объём.
    std::panic::catch_unwind(move || run(&corners, &cuts))
        .ok()
        .flatten()
}

fn run(corners: &[[Vec3; 3]], cuts: &[Cut]) -> Option<Exact> {
    let (whole, origin) = welded(corners)?;
    let report = whole.topology_report();
    // Дыры, рёбра на три треугольника, вывернутые куски — не замкнутое тело.
    if !report.is_closed_manifold() || report.orientation_conflicts > 0 {
        return None;
    }
    let engine = Engine::default();
    let pieces = whole.connected_components(ComponentConnectivity::Edge);
    let count = pieces.component_count();
    if count == 0 || count > MAX_PIECES {
        return None;
    }
    let piece = |k: usize| -> Option<(Mesh, Vec<Option<usize>>)> {
        let list: Vec<u32> = pieces.triangle_indices(k).collect();
        let (m, from) = submesh(&whole, &list)?;
        // Вывернутый кусок (внутрь лицом) — не тело.
        if m.topology_report().signed_volume <= 0.0 {
            return None;
        }
        Some((m, from.into_iter().map(|t| origin[t as usize]).collect()))
    };
    let (mut mesh, mut from) = piece(0)?;
    // Куски модели (голова и шляпа) могут входить друг в друга: сначала одно тело.
    for k in 1..count {
        let (other, other_from) = piece(k)?;
        (mesh, from) = step(&engine, &mesh, &from, &other, Some(&other_from), true)?;
    }
    for cut in cuts {
        let tool = figure_mesh(cut)?;
        (mesh, from) = step(&engine, &mesh, &from, &tool, None, cut.add)?;
    }
    let report = mesh.topology_report();
    // Плоские треугольники-нити (три точки на одной прямой) Crater оставляет на швах
    // реза; `is_closed_manifold` их не прощает, и рез уходил в объём. Тело от них не
    // дырявое: смотрим только на дыры, лишние и вывернутые рёбра.
    let closed = report.boundary_edges == 0
        && report.non_manifold_edges == 0
        && report.orientation_conflicts == 0;
    if !closed || mesh.triangle_count() == 0 {
        return None;
    }
    let v = mesh.vertices();
    let triangles = mesh
        .triangles()
        .iter()
        .map(|t| t.map(|i| Vec3::from_array(v[i as usize])))
        .collect();
    Some((triangles, from))
}

/// Один проход: `a` плюс или минус `b`; у каждого нового треугольника — откуда он.
fn step(
    engine: &Engine,
    a: &Mesh,
    a_from: &[Option<usize>],
    b: &Mesh,
    b_from: Option<&[Option<usize>]>,
    add: bool,
) -> Option<(Mesh, Vec<Option<usize>>)> {
    let request = BooleanRequest {
        operation: if add {
            BooleanOperation::Union
        } else {
            BooleanOperation::Difference
        },
        ..BooleanRequest::default()
    };
    let out = engine.boolean(a, b, request).ok()?;
    // Приблизительный ответ через поле — это уже не точный путь.
    if out.diagnostics.approximate {
        return None;
    }
    let provenance = out.triangle_provenance?;
    if provenance.len() != out.mesh.triangle_count() {
        return None;
    }
    let from = provenance
        .iter()
        .map(|p| {
            let k = p.source_triangle as usize;
            match p.operand {
                BooleanOperand::A => a_from.get(k).copied().flatten(),
                BooleanOperand::B => b_from.and_then(|f| f.get(k).copied().flatten()),
            }
        })
        .collect();
    Some((out.mesh, from))
}

/// Склеить сетку по положению вершин: швы картинки и материалов раздваивают вершины,
/// а для Crater это дыры. У каждого треугольника — номер исходного.
fn welded(corners: &[[Vec3; 3]]) -> Option<(Mesh, Vec<Option<usize>>)> {
    let mut index: HashMap<[u32; 3], u32> = HashMap::new();
    let mut points: Vec<[f32; 3]> = Vec::new();
    let mut triangles = Vec::with_capacity(corners.len());
    let mut origin = Vec::with_capacity(corners.len());
    for (k, t) in corners.iter().enumerate() {
        let ids = t.map(|p| {
            *index
                .entry(p.to_array().map(|v| (v + 0.0).to_bits()))
                .or_insert_with(|| {
                    points.push(p.to_array());
                    points.len() as u32 - 1
                })
        });
        if ids[0] == ids[1] || ids[1] == ids[2] || ids[0] == ids[2] {
            continue;
        }
        if (t[1] - t[0]).cross(t[2] - t[0]).length_squared() == 0.0 {
            continue;
        }
        triangles.push(ids);
        origin.push(Some(k));
    }
    let mesh = Mesh::new(points, triangles).ok()?;
    Some((mesh, origin))
}

/// Часть сетки из перечисленных треугольников; у каждого — его номер в целой сетке.
fn submesh(whole: &Mesh, list: &[u32]) -> Option<(Mesh, Vec<u32>)> {
    let v = whole.vertices();
    let t = whole.triangles();
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut points = Vec::new();
    let mut triangles = Vec::with_capacity(list.len());
    for k in list {
        let tri = t.get(*k as usize)?;
        triangles.push(tri.map(|i| {
            *map.entry(i).or_insert_with(|| {
                points.push(v[i as usize]);
                points.len() as u32 - 1
            })
        }));
    }
    Some((Mesh::new(points, triangles).ok()?, list.to_vec()))
}

/// Сетка фигуры в осях модели, лицом наружу.
fn figure_mesh(cut: &Cut) -> Option<Mesh> {
    let (points, triangles): (Vec<Vec3>, Vec<[u32; 3]>) = match cut.figure {
        Figure::Box => {
            let m = crater::primitives::cube(2.0).ok()?;
            (to_vec3(m.vertices()), m.triangles().to_vec())
        }
        Figure::Ball => {
            let m = crater::primitives::uv_sphere(1.0, ROUND, ROUND / 2).ok()?;
            (to_vec3(m.vertices()), m.triangles().to_vec())
        }
        Figure::Cylinder => cylinder(),
    };
    // Единичная фигура (половины сторон 1) → размер, поворот, место.
    let half = match cut.figure {
        // Цилиндр круглый: радиус — меньшая из половин X и Z (как в figure_distance).
        Figure::Cylinder => {
            let r = cut.half.x.min(cut.half.z);
            Vec3::new(r, cut.half.y, r)
        }
        _ => cut.half,
    };
    if !(half.min_element() > 0.0 && half.is_finite()) {
        return None;
    }
    let points = points
        .iter()
        .map(|p| (cut.center + cut.turn * (*p * half)).to_array())
        .collect();
    let mesh = Mesh::new(points, triangles).ok()?;
    (mesh.topology_report().signed_volume > 0.0).then_some(mesh)
}

fn to_vec3(v: &[[f32; 3]]) -> Vec<Vec3> {
    v.iter().map(|p| Vec3::from_array(*p)).collect()
}

/// Цилиндр радиуса 1 от y = −1 до y = 1, лицом наружу.
fn cylinder() -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let n = ROUND;
    let mut points = vec![Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0)];
    for k in 0..n {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        points.push(Vec3::new(c, -1.0, s));
        points.push(Vec3::new(c, 1.0, s));
    }
    let low = |k: u32| 2 + (k % n) * 2;
    let high = |k: u32| 3 + (k % n) * 2;
    let mut triangles = Vec::new();
    for k in 0..n {
        let (a, b) = (k, k + 1);
        // Угол растёт от X к Z: снаружи сбоку обход идёт против часовой.
        triangles.push([low(a), high(a), low(b)]);
        triangles.push([low(b), high(a), high(b)]);
        triangles.push([0, low(a), low(b)]);
        triangles.push([1, high(b), high(a)]);
    }
    (points, triangles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;

    fn cube_corners(center: Vec3, h: f32) -> Vec<[Vec3; 3]> {
        let m = crater::primitives::cube(2.0 * h).unwrap();
        let v = m.vertices();
        m.triangles()
            .iter()
            .map(|t| t.map(|i| Vec3::from_array(v[i as usize]) + center))
            .collect()
    }

    fn volume(t: &[[Vec3; 3]]) -> f32 {
        t.iter().map(|[a, b, c]| a.dot(b.cross(*c)) / 6.0).sum()
    }

    #[test]
    fn figures_face_outwards() {
        for figure in [Figure::Box, Figure::Ball, Figure::Cylinder] {
            let cut = Cut {
                figure,
                add: false,
                center: Vec3::ZERO,
                turn: Quat::from_rotation_y(0.4),
                half: Vec3::new(1.0, 2.0, 1.0),
            };
            let m = figure_mesh(&cut).expect("фигура строится");
            assert!(m.topology_report().is_closed_manifold(), "{figure:?}");
        }
    }

    #[test]
    fn box_cut_from_box_is_exact() {
        let model = cube_corners(Vec3::ZERO, 1.0);
        let cut = Cut {
            figure: Figure::Box,
            add: false,
            center: Vec3::splat(1.0),
            turn: Quat::IDENTITY,
            half: Vec3::splat(0.5),
        };
        let (t, from) = exact_cuts(&model, &[cut]).expect("точный путь");
        // 8 − 0,125: вырезан угол-кубик со стороной 0,5.
        assert!((volume(&t) - 7.875).abs() < 1e-4, "{}", volume(&t));
        assert_eq!(t.len(), from.len());
        assert!(from.iter().any(|f| f.is_none()), "есть грани фигуры");
        assert!(from.iter().any(|f| f.is_some()), "есть грани модели");
    }

    #[test]
    fn overlapping_pieces_become_one_body() {
        // Две коробки входят друг в друга: сначала сливаются в одно тело.
        let mut model = cube_corners(Vec3::ZERO, 1.0);
        model.extend(cube_corners(Vec3::new(1.0, 0.0, 0.0), 1.0));
        let cut = Cut {
            figure: Figure::Ball,
            add: false,
            center: Vec3::new(2.0, 0.0, 0.0),
            turn: Quat::IDENTITY,
            half: Vec3::splat(0.5),
        };
        let (t, _) = exact_cuts(&model, &[cut]).expect("точный путь");
        // Тело 3×2×2 = 12 минус полшара радиуса 0,5 (у многогранника чуть меньше).
        let half_ball = 2.0 / 3.0 * std::f32::consts::PI * 0.125;
        assert!(
            (volume(&t) - (12.0 - half_ball)).abs() < 0.01,
            "{}",
            volume(&t)
        );
    }

    #[test]
    fn open_model_goes_the_old_way() {
        let mut model = cube_corners(Vec3::ZERO, 1.0);
        model.pop();
        let cut = Cut {
            figure: Figure::Ball,
            add: false,
            center: Vec3::splat(1.0),
            turn: Quat::IDENTITY,
            half: Vec3::splat(0.5),
        };
        assert!(exact_cuts(&model, &[cut]).is_none());
    }
}
