//! Кусочки моделей (Кл.1, `docs/roadmap/kusochki.md`): части моделей из файлов режутся
//! на маленькие куски по 64 вершины и до 124 треугольников (meshoptimizer), и видеокарта
//! сама выбрасывает куски вне кадра и куски, повёрнутые от камеры спиной
//! (`shaders/model_cull.slang`). Картинка та же: отброшенный кусок не дал бы ни одного
//! пикселя.
//!
//! Процессор — эталон: `draw_list` (только в тестах) считает ровно то же, что шейдер, по
//! тем же словам; шейдер переведён с него строка в строку.
//!
//! Как устроено:
//! - [`split`] при загрузке буфера моделей переставляет треугольники части так, чтобы
//!   треугольники одного куска шли подряд, и даёт куски с их шаром и «конусом нормалей».
//!   Часть в буфере занимает те же вершины, что и раньше, — только в другом порядке, —
//!   поэтому карты теней и путь без кусков рисуют её как прежде.
//! - Кадр для каждого места модели, у которого часть задевает пирамиду взгляда, пишет
//!   «задание» ([`JOB_WORDS`] слов): место, первый кусок, сколько кусков, первое окно в
//!   списке рисования. Видеокарта на каждый кусок задания пишет одну команду
//!   `VkDrawIndirectCommand`: вершины куска или ноль вершин, если кусок отброшен.
//! - Спиной кусок отбрасывается только у замкнутой части (каждое ребро — у двух
//!   треугольников, обход согласован): у неё задняя сторона всегда закрыта передней. И
//!   только если глаз вне шара части — иначе он может быть внутри модели.

use glam::Vec3;
#[cfg(test)]
use glam::{Mat3, Mat4, Vec4};
use std::collections::HashMap;

/// Вершин в куске не больше (как у NVIDIA и в Nanite).
pub(crate) const MAX_VERTICES: usize = 64;
/// Треугольников в куске не больше: 124, а не 128 — так советует meshoptimizer для
/// видеокарт NVIDIA.
pub(crate) const MAX_TRIANGLES: usize = 124;
/// Треугольников в «запасном» куске — из тех, что meshoptimizer не взял (вырожденные):
/// у такого куска не больше 192 вершин (предел оценки шара — 256).
const SPARE_TRIANGLES: usize = 64;
/// Слов на кусок в буфере моделей: середина шара (3), радиус, ось конуса (3), порог
/// конуса, первая вершина, число вершин, два запасных. Как CLUSTER_WORDS в
/// `model_cull.slang`.
pub(crate) const CLUSTER_WORDS: usize = 12;
/// Слов на задание: место модели плюс 1 (бит [`NO_CONE`] — спиной не отбрасывать),
/// первый кусок, сколько кусков, первое окно в списке рисования. Как JOB_WORDS в
/// `model_cull.slang`.
pub(crate) const JOB_WORDS: usize = 4;
/// Бит задания: спиной не отбрасывать (глаз внутри шара части или поворот с зеркалом).
pub(crate) const NO_CONE: u32 = 1 << 31;
/// Порог конуса, при котором кусок спиной не отбрасывается никогда (часть не замкнута):
/// скалярное произведение не больше длины, а тут нужна вдвое большая.
const NEVER: f32 = 2.0;
/// Запас шара куска при проверках: числа шейдера и процессора могут чуть разойтись у
/// самой границы, запас делает ответ «виден» с обеих сторон.
#[cfg(test)]
const MARGIN: f32 = 1e-3;

/// Кусок части: шар, конус нормалей и какие треугольники (по порядку после перестановки).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cluster {
    pub center: Vec3,
    pub radius: f32,
    /// Ось конуса нормалей и порог (косинус половины угла); [`NEVER`] — спиной не
    /// отбрасывать.
    pub axis: Vec3,
    pub cutoff: f32,
    /// Первый треугольник куска в переставленной части и сколько их.
    pub first: u32,
    pub triangles: u32,
}

/// Часть, нарезанная на куски.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PartClusters {
    /// Новый порядок треугольников: `order[i]` — номер исходного треугольника на месте `i`.
    pub order: Vec<u32>,
    pub clusters: Vec<Cluster>,
    /// Замкнута ли часть (тогда у кусков есть конус).
    pub closed: bool,
}

/// Режет треугольники части на куски. Каждый исходный треугольник попадает ровно в один
/// кусок.
pub(crate) fn split(triangles: &[[Vec3; 3]]) -> PartClusters {
    if triangles.is_empty() {
        return PartClusters::default();
    }
    // Общие вершины по точному совпадению места: meshoptimizer нужен список номеров.
    let mut unique: HashMap<[u32; 3], u32> = HashMap::new();
    let mut points: Vec<f32> = Vec::new();
    let mut indices: Vec<u32> = Vec::with_capacity(triangles.len() * 3);
    for t in triangles {
        for v in t {
            let key = v.to_array().map(f32::to_bits);
            let next = unique.len() as u32;
            let id = *unique.entry(key).or_insert_with(|| {
                points.extend(v.to_array());
                next
            });
            indices.push(id);
        }
    }
    let bytes: Vec<u8> = points.iter().flat_map(|p| p.to_le_bytes()).collect();
    let Ok(vertices) = meshopt::VertexDataAdapter::new(&bytes, 12, 0) else {
        return whole(triangles);
    };
    let (closed, inverted) = closed_surface(&indices, &points);

    // Исходные треугольники по тройке номеров (по возрастанию: meshoptimizer может начать
    // обход треугольника с другой вершины).
    let mut by_key: HashMap<[u32; 3], Vec<u32>> = HashMap::new();
    for (i, t) in indices.chunks_exact(3).enumerate().rev() {
        let mut key = [t[0], t[1], t[2]];
        key.sort_unstable();
        by_key.entry(key).or_default().push(i as u32);
    }
    let meshlets = meshopt::build_meshlets(&indices, &vertices, MAX_VERTICES, MAX_TRIANGLES, 0.25);
    let mut taken = vec![false; triangles.len()];
    let mut groups: Vec<Vec<u32>> = Vec::with_capacity(meshlets.len() + 1);
    for m in meshlets.iter() {
        let mut group = Vec::with_capacity(m.triangles.len() / 3);
        for t in m.triangles.chunks_exact(3) {
            let mut key = [t[0], t[1], t[2]].map(|k| m.vertices[k as usize]);
            key.sort_unstable();
            if let Some(i) = by_key.get_mut(&key).and_then(Vec::pop) {
                taken[i as usize] = true;
                group.push(i);
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
    }
    // Что meshoptimizer не взял (вырожденные треугольники), — запасными кусками.
    let spare: Vec<u32> = (0..triangles.len() as u32)
        .filter(|&i| !taken[i as usize])
        .collect();
    groups.extend(spare.chunks(SPARE_TRIANGLES).map(<[u32]>::to_vec));

    let mut order = Vec::with_capacity(triangles.len());
    let mut clusters = Vec::with_capacity(groups.len());
    for group in &groups {
        let corners: Vec<u32> = group
            .iter()
            .flat_map(|&i| indices[3 * i as usize..3 * i as usize + 3].iter().copied())
            .collect();
        let b = meshopt::compute_cluster_bounds(&corners, &vertices);
        let mut axis = Vec3::from_array(b.cone_axis);
        if inverted {
            axis = -axis;
        }
        clusters.push(Cluster {
            center: Vec3::from_array(b.center),
            radius: b.radius,
            axis,
            cutoff: if closed { b.cone_cutoff } else { NEVER },
            first: order.len() as u32,
            triangles: group.len() as u32,
        });
        order.extend_from_slice(group);
    }
    PartClusters {
        order,
        clusters,
        closed,
    }
}

/// Запасной ответ: вся часть одним куском без конуса.
fn whole(triangles: &[[Vec3; 3]]) -> PartClusters {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for v in triangles.iter().flatten() {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    let center = (lo + hi) * 0.5;
    let radius = triangles
        .iter()
        .flatten()
        .map(|v| v.distance(center))
        .fold(0.0, f32::max);
    PartClusters {
        order: (0..triangles.len() as u32).collect(),
        clusters: vec![Cluster {
            center,
            radius,
            axis: Vec3::Z,
            cutoff: NEVER,
            first: 0,
            triangles: triangles.len() as u32,
        }],
        closed: false,
    }
}

/// Замкнута ли поверхность (каждое направленное ребро ровно у одного треугольника, и
/// обратное ему — тоже ровно у одного) и вывернута ли она (обход по часовой снаружи:
/// объём со знаком меньше нуля).
fn closed_surface(indices: &[u32], points: &[f32]) -> (bool, bool) {
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for t in indices.chunks_exact(3) {
        if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
            return (false, false);
        }
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *edges.entry((a, b)).or_default() += 1;
        }
    }
    let closed = edges
        .iter()
        .all(|(&(a, b), &n)| n == 1 && edges.get(&(b, a)) == Some(&1));
    if !closed {
        return (false, false);
    }
    let p = |i: u32| Vec3::from_slice(&points[3 * i as usize..3 * i as usize + 3]);
    let volume: f64 = indices
        .chunks_exact(3)
        .map(|t| f64::from(p(t[0]).dot(p(t[1]).cross(p(t[2])))))
        .sum();
    (true, volume < 0.0)
}

/// Плоскости пирамиды взгляда из матрицы «мир → экран» — как `view3d::Frustum::new`
/// (способ Грибба и Хартманна) и как `frustum_planes` в `model_cull.slang`.
#[cfg(test)]
pub(crate) fn planes(view_proj: Mat4) -> [Vec4; 6] {
    let r = |i: usize| view_proj.row(i);
    let raw = [
        r(3) + r(0),
        r(3) - r(0),
        r(3) + r(1),
        r(3) - r(1),
        r(2),
        r(3) - r(2),
    ];
    raw.map(|p| p / p.truncate().length().max(1e-12))
}

/// Виден ли кусок места (`rot`, `at`) — как `cluster_visible` в `model_cull.slang`.
/// «Нет» — только если кусок точно вне пирамиды или (при `cone`) повёрнут от глаза
/// всеми треугольниками.
#[cfg(test)]
pub(crate) fn visible(
    c: &Cluster,
    rot: Mat3,
    at: Vec3,
    planes: &[Vec4; 6],
    eye: Vec3,
    cone: bool,
) -> bool {
    let center = rot * c.center + at;
    let r = grown(c.radius);
    for p in planes {
        if p.truncate().dot(center) + p.w < -r {
            return false;
        }
    }
    if cone {
        // Формула meshoptimizer без вершины конуса (Real-Time Rendering, 19.3).
        let d = center - eye;
        if d.dot(rot * c.axis) >= c.cutoff * d.length() + r {
            return false;
        }
    }
    true
}

/// Шар, в котором лежат все шары `spheres` (части модели, Кл.3): середина — середина их
/// общей коробки. `None` — шаров нет.
pub(crate) fn union_sphere(spheres: &[(Vec3, f32)]) -> Option<(Vec3, f32)> {
    let (lo, hi) = spheres.iter().fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(lo, hi), &(c, r)| (lo.min(c - r), hi.max(c + r)),
    );
    if spheres.is_empty() {
        return None;
    }
    let center = (lo + hi) * 0.5;
    let radius = spheres
        .iter()
        .map(|&(c, r)| c.distance(center) + r)
        .fold(0.0, f32::max);
    // Запас на округление: шар части не должен вылезать даже на волос.
    Some((center, radius * (1.0 + 1e-5) + 1e-6))
}

/// Слова куска для буфера моделей: `first_vertex` — его первая вершина в буфере.
pub(crate) fn cluster_words(c: &Cluster, first_vertex: u32) -> [u32; CLUSTER_WORDS] {
    let mut w = [0u32; CLUSTER_WORDS];
    for (k, v) in c
        .center
        .to_array()
        .into_iter()
        .chain([c.radius])
        .chain(c.axis.to_array())
        .chain([c.cutoff])
        .enumerate()
    {
        w[k] = v.to_bits();
    }
    w[8] = first_vertex;
    w[9] = c.triangles * 3;
    w
}

#[cfg(test)]
fn read_cluster(words: &[u32]) -> Option<(Cluster, u32)> {
    let f = |k: usize| words.get(k).copied().map(f32::from_bits);
    let c = Cluster {
        center: Vec3::new(f(0)?, f(1)?, f(2)?),
        radius: f(3)?,
        axis: Vec3::new(f(4)?, f(5)?, f(6)?),
        cutoff: f(7)?,
        first: 0,
        triangles: *words.get(9)? / 3,
    };
    Some((c, *words.get(8)?))
}

/// Окно ждёт второго прохода (Кл.2): кусок в кадре, но закрыт по глубине прошлого кадра.
#[cfg(test)]
pub(crate) const LATE: u32 = 1;

/// Список рисования, который пишет `model_cull.slang` в первом проходе: на каждое окно —
/// команда `VkDrawIndirectCommand` (вершин, мест, первая вершина, первое место). `jobs` —
/// задания по [`JOB_WORDS`] слов, `clusters` — слова кусков, `instances` — места моделей
/// по [`crate::space::SHAPE_INSTANCE_WORDS`] слов, `slots` — окон всего. `hiz` —
/// пирамида глубины прошлого кадра (Кл.2): кусок, закрытый по ней, не рисуется, а
/// получает метку [`LATE`] для второго прохода. Ответ — команды, метки окон и сколько
/// кусков и треугольников видно.
#[cfg(test)]
pub(crate) fn draw_list(
    jobs: &[u32],
    clusters: &[u32],
    instances: &[u32],
    slots: u32,
    view_proj: Mat4,
    eye: Vec3,
    hiz: Option<&[u32]>,
) -> (Vec<[u32; 4]>, Vec<u32>, u32, u32) {
    let planes = planes(view_proj);
    let mut out = vec![[0u32; 4]; slots as usize];
    let mut late = vec![0u32; slots as usize];
    let (mut seen, mut triangles) = (0, 0);
    for slot in 0..slots {
        let Some((c, first, place, rot, at, cone)) = slot_cluster(jobs, clusters, instances, slot)
        else {
            continue;
        };
        if !visible(&c, rot, at, &planes, eye, cone) {
            continue;
        }
        if hiz.is_some_and(|h| crate::hiz::occluded(h, rot * c.center + at, grown(c.radius))) {
            late[slot as usize] = LATE;
            continue;
        }
        out[slot as usize] = command(&c, first, place);
        seen += 1;
        triangles += c.triangles;
    }
    (out, late, seen, triangles)
}

/// Второй проход (Кл.2): окна с меткой [`LATE`] проверяются по пирамиде глубины этого
/// кадра (её построили по тому, что нарисовал первый проход) — как `model_cull.slang` с
/// `pc.target == 1`. Ответ — второй список, сколько кусков и треугольников видно.
#[cfg(test)]
pub(crate) fn late_list(
    jobs: &[u32],
    clusters: &[u32],
    instances: &[u32],
    late: &[u32],
    hiz: &[u32],
) -> (Vec<[u32; 4]>, u32, u32) {
    let mut out = vec![[0u32; 4]; late.len()];
    let (mut seen, mut triangles) = (0, 0);
    for (slot, &mark) in late.iter().enumerate() {
        if mark != LATE {
            continue;
        }
        let Some((c, first, place, rot, at, _)) =
            slot_cluster(jobs, clusters, instances, slot as u32)
        else {
            continue;
        };
        if crate::hiz::occluded(hiz, rot * c.center + at, grown(c.radius)) {
            continue;
        }
        out[slot] = command(&c, first, place);
        seen += 1;
        triangles += c.triangles;
    }
    (out, seen, triangles)
}

#[cfg(test)]
/// Шар куска с запасом (как в `visible` и `model_cull.slang`).
fn grown(radius: f32) -> f32 {
    radius * (1.0 + MARGIN) + MARGIN
}

#[cfg(test)]
fn command(c: &Cluster, first: u32, place: u32) -> [u32; 4] {
    [
        c.triangles * 3,
        1,
        first,
        crate::space::MODEL_INSTANCE | place,
    ]
}

/// Кусок окна `slot`: сам кусок, его первая вершина, место плюс 1, поворот и сдвиг места,
/// можно ли отбрасывать спиной.
#[cfg(test)]
fn slot_cluster(
    jobs: &[u32],
    clusters: &[u32],
    instances: &[u32],
    slot: u32,
) -> Option<(Cluster, u32, u32, Mat3, Vec3, bool)> {
    let (place, cluster, cone) = job_of(jobs, slot)?;
    let words = crate::space::SHAPE_INSTANCE_WORDS;
    let m = instances.get((place as usize - 1) * words..place as usize * words)?;
    let (c, first) = read_cluster(
        clusters
            .get(cluster as usize * CLUSTER_WORDS..)
            .unwrap_or(&[]),
    )?;
    let f = |k: usize| f32::from_bits(m[k]);
    let rot = Mat3::from_cols(
        Vec3::new(f(0), f(1), f(2)),
        Vec3::new(f(3), f(4), f(5)),
        Vec3::new(f(6), f(7), f(8)),
    );
    let at = Vec3::new(f(9), f(10), f(11));
    Some((c, first, place, rot, at, cone))
}

/// Задание окна `slot`: место плюс 1, номер куска и можно ли отбрасывать спиной — как
/// `job_of` в `model_cull.slang` (поиск делением пополам по первым окнам заданий).
#[cfg(test)]
fn job_of(jobs: &[u32], slot: u32) -> Option<(u32, u32, bool)> {
    let count = jobs.len() / JOB_WORDS;
    if count == 0 {
        return None;
    }
    let (mut lo, mut hi) = (0usize, count - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if jobs[mid * JOB_WORDS + 3] <= slot {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let j = &jobs[lo * JOB_WORDS..lo * JOB_WORDS + JOB_WORDS];
    let k = slot.checked_sub(j[3])?;
    if k >= j[2] {
        return None;
    }
    let place = j[0] & !NO_CONE;
    (place > 0).then_some((place, j[1] + k, j[0] & NO_CONE == 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Шар модели (Кл.3) накрывает шары всех частей: отсев шаром модели на процессоре
    /// не теряет ни одной части, которую нашёл бы перебор частей.
    #[test]
    fn union_sphere_holds_every_part() {
        assert_eq!(union_sphere(&[]), None);
        let mut seed = 11u32;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % 10_000) as f32 / 1000.0 - 5.0
        };
        for n in 1..40 {
            let parts: Vec<(Vec3, f32)> = (0..n)
                .map(|_| (Vec3::new(rnd(), rnd(), rnd()), rnd().abs() * 0.3))
                .collect();
            let (c, r) = union_sphere(&parts).unwrap();
            for &(pc, pr) in &parts {
                assert!(pc.distance(c) + pr <= r, "часть {pc} {pr} вне шара {c} {r}");
            }
        }
        let one = union_sphere(&[(Vec3::new(1.0, 2.0, 3.0), 0.5)]).unwrap();
        assert!(one.0.distance(Vec3::new(1.0, 2.0, 3.0)) < 1e-6 && (one.1 - 0.5).abs() < 1e-4);
    }

    /// Шар из треугольников (замкнутый, обход против часовой снаружи).
    fn ball(rings: usize, segments: usize, r: f32) -> Vec<[Vec3; 3]> {
        let point = |i: usize, j: usize| {
            let theta = std::f32::consts::PI * i as f32 / rings as f32;
            let phi = std::f32::consts::TAU * (j % segments) as f32 / segments as f32;
            if i == 0 {
                return Vec3::new(0.0, 0.0, r);
            }
            if i == rings {
                return Vec3::new(0.0, 0.0, -r);
            }
            r * Vec3::new(
                theta.sin() * phi.cos(),
                theta.sin() * phi.sin(),
                theta.cos(),
            )
        };
        let mut out = Vec::new();
        for i in 0..rings {
            for j in 0..segments {
                let (a, b, c, d) = (
                    point(i, j),
                    point(i, j + 1),
                    point(i + 1, j),
                    point(i + 1, j + 1),
                );
                if i > 0 {
                    out.push([a, c, b]);
                }
                if i + 1 < rings {
                    out.push([b, c, d]);
                }
            }
        }
        out
    }

    fn outward(t: &[Vec3; 3]) -> bool {
        let n = (t[1] - t[0]).cross(t[2] - t[0]);
        n.dot((t[0] + t[1] + t[2]) / 3.0) > 0.0
    }

    #[test]
    fn ball_is_closed_and_every_triangle_lands_in_one_piece() {
        let tris = ball(24, 48, 1.0);
        assert!(tris.iter().all(outward), "шар теста обращён наружу");
        let p = split(&tris);
        assert!(p.closed, "шар замкнут");
        let mut seen = p.order.clone();
        seen.sort_unstable();
        assert_eq!(seen, (0..tris.len() as u32).collect::<Vec<_>>());
        assert!(p.clusters.len() >= tris.len() / MAX_TRIANGLES);
        let mut next = 0;
        for c in &p.clusters {
            assert_eq!(c.first, next, "куски подряд");
            assert!(c.triangles as usize <= MAX_TRIANGLES);
            assert!(c.cutoff < 1.0, "у куска шара есть конус");
            next += c.triangles;
            // Шар куска накрывает его треугольники.
            for &i in &p.order[c.first as usize..(c.first + c.triangles) as usize] {
                for v in tris[i as usize] {
                    assert!(v.distance(c.center) <= c.radius * 1.0001 + 1e-5);
                }
            }
        }
        assert_eq!(next as usize, tris.len());
    }

    #[test]
    fn open_part_never_drops_back_pieces_and_inverted_ball_flips_the_cone() {
        let mut tris = ball(12, 24, 1.0);
        tris.pop();
        let open = split(&tris);
        assert!(!open.closed);
        assert!(open.clusters.iter().all(|c| c.cutoff == NEVER));
        // Вывернутый шар (обход по часовой снаружи): нормали граней по обходу смотрят
        // внутрь, а конус всё равно наружу — отброшена должна быть дальняя сторона,
        // закрытая ближней, а не ближняя.
        let inverted: Vec<[Vec3; 3]> = ball(12, 24, 1.0)
            .iter()
            .map(|t| [t[0], t[2], t[1]])
            .collect();
        let p = split(&inverted);
        assert!(p.closed);
        for c in &p.clusters {
            assert!(c.axis.dot(c.center) > 0.0, "ось вывернутого куска — наружу");
        }
    }

    /// Точный ответ перебором: виден ли хоть один треугольник куска — задевает ли его
    /// пирамиду и смотрит ли он к глазу (или часть не замкнута).
    fn any_triangle_matters(
        tris: &[[Vec3; 3]],
        planes: &[Vec4; 6],
        eye: Vec3,
        rot: Mat3,
        at: Vec3,
        cone: bool,
    ) -> bool {
        tris.iter().any(|t| {
            let w = t.map(|v| rot * v + at);
            // Треугольник целиком за одной плоскостью — его нет.
            let inside = planes
                .iter()
                .all(|p| w.iter().any(|v| p.truncate().dot(*v) + p.w >= 0.0));
            let front = (w[1] - w[0]).cross(w[2] - w[0]).dot(eye - w[0]) > 0.0;
            inside && (front || !cone)
        })
    }

    #[test]
    fn dropped_pieces_never_have_a_visible_triangle() {
        let tris = ball(32, 64, 2.0);
        let p = split(&tris);
        let mut dropped = 0;
        let mut total = 0;
        for (k, eye) in [
            Vec3::new(0.0, -9.0, 1.0),
            Vec3::new(5.0, 3.0, -2.0),
            Vec3::new(0.5, -3.0, 0.2),
        ]
        .into_iter()
        .enumerate()
        {
            let rot = Mat3::from_rotation_z(0.3 * k as f32) * Mat3::from_rotation_x(0.2);
            let at = Vec3::new(0.3, 0.1, 0.0);
            let view = Mat4::look_at_rh(eye, at + Vec3::new(0.4, 0.0, 0.0), Vec3::Z);
            let proj = Mat4::perspective_rh(0.7, 1.5, 0.1, 100.0);
            let planes = planes(proj * view);
            for c in &p.clusters {
                let own: Vec<[Vec3; 3]> = p.order
                    [c.first as usize..(c.first + c.triangles) as usize]
                    .iter()
                    .map(|&i| tris[i as usize])
                    .collect();
                total += 1;
                if !visible(c, rot, at, &planes, eye, true) {
                    dropped += 1;
                    assert!(
                        !any_triangle_matters(&own, &planes, eye, rot, at, true),
                        "отброшенный кусок с видимым треугольником"
                    );
                }
            }
        }
        // Около половины шара всегда спиной, и часть его вне узкой пирамиды.
        assert!(dropped * 3 > total, "отброшено {dropped} из {total}");
    }

    #[test]
    fn draw_list_writes_one_command_per_slot() {
        let tris = ball(16, 32, 1.0);
        let p = split(&tris);
        let mut clusters = Vec::new();
        for c in &p.clusters {
            clusters.extend(cluster_words(c, 100 + c.first * 3));
        }
        let place = |x: f32| {
            let mut w = [0u32; crate::space::SHAPE_INSTANCE_WORDS];
            for (k, v) in Mat3::IDENTITY
                .to_cols_array()
                .into_iter()
                .chain([x, 0.0, 0.0])
                .enumerate()
            {
                w[k] = v.to_bits();
            }
            w
        };
        // Два места: перед камерой и далеко сбоку.
        let instances: Vec<u32> = place(0.0).into_iter().chain(place(500.0)).collect();
        let n = p.clusters.len() as u32;
        let jobs = [1, 0, n, 0, 2 | NO_CONE, 0, n, n];
        let eye = Vec3::new(0.0, -6.0, 0.0);
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Z);
        let proj = Mat4::perspective_rh(0.8, 1.0, 0.1, 100.0);
        let (list, late, seen, triangles) =
            draw_list(&jobs, &clusters, &instances, 2 * n, proj * view, eye, None);
        assert_eq!(list.len(), 2 * n as usize);
        assert!(late.iter().all(|&m| m == 0));
        // Второе место вне кадра: все команды пустые.
        assert!(list[n as usize..].iter().all(|c| *c == [0; 4]));
        let drawn: Vec<_> = list[..n as usize].iter().filter(|c| c[0] > 0).collect();
        assert_eq!(drawn.len() as u32, seen);
        assert!(
            seen > 0 && seen < n,
            "видно {seen} из {n}: задняя сторона отброшена"
        );
        assert_eq!(drawn.iter().map(|c| c[0] / 3).sum::<u32>(), triangles);
        for c in drawn {
            assert_eq!(c[1], 1);
            assert_eq!(c[3], crate::space::MODEL_INSTANCE | 1);
            assert!(c[2] >= 100);
        }
        // Окно за концом заданий — пустое.
        assert_eq!(job_of(&jobs, 2 * n), None);
    }

    /// Кл.2: что отбросила старая глубина, возвращает второй проход, если по глубине
    /// этого кадра кусок открыт; закрытый стеной кусок не рисуется ни в одном проходе.
    #[test]
    fn second_pass_brings_back_what_old_depth_hid() {
        let tris = ball(16, 32, 1.0);
        let p = split(&tris);
        let mut clusters = Vec::new();
        for c in &p.clusters {
            clusters.extend(cluster_words(c, c.first * 3));
        }
        let mut instances = [0u32; crate::space::SHAPE_INSTANCE_WORDS];
        for (k, v) in Mat3::IDENTITY
            .to_cols_array()
            .into_iter()
            .chain([0.0; 3])
            .enumerate()
        {
            instances[k] = v.to_bits();
        }
        let n = p.clusters.len() as u32;
        let jobs = [1, 0, n, 0];
        let eye = Vec3::new(0.0, -6.0, 0.0);
        let vp = Mat4::perspective_infinite_reverse_rh(0.8, 1.0, 0.1)
            * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Z);
        let (w, h) = (64, 64);
        // Глубина сплошной стены на расстоянии `at` от глаза (обратная: 0,1 / расстояние).
        let wall = |at: f32| crate::hiz::build(&vec![0.1 / at; w * h], 64, 64, 1, vp);
        let (all, _, seen_all, _) = draw_list(&jobs, &clusters, &instances, n, vp, eye, None);
        // Старая глубина: стена у самого глаза — первый проход отложил всё видимое.
        let (first, late, seen, _) =
            draw_list(&jobs, &clusters, &instances, n, vp, eye, Some(&wall(0.2)));
        assert_eq!(seen, 0);
        assert!(first.iter().all(|c| *c == [0; 4]));
        assert_eq!(late.iter().filter(|&&m| m == LATE).count() as u32, seen_all);
        // Этот кадр пустой: второй проход рисует ровно то же, что без отсева.
        let (second, seen2, _) =
            late_list(&jobs, &clusters, &instances, &late, &wall(f32::INFINITY));
        assert_eq!(second, all);
        assert_eq!(seen2, seen_all);
        // Стена между глазом и шаром: шар не рисуется ни в одном проходе.
        let (second, seen2, _) = late_list(&jobs, &clusters, &instances, &late, &wall(3.0));
        assert_eq!(seen2, 0);
        assert!(second.iter().all(|c| *c == [0; 4]));
    }
}
