//! Мелкая граница материалов у сетки формы (Тр.4в). Материал у сетки — по вершинам, и
//! треугольник на границе двух материалов красится одним из них: граница выходит зубцами
//! в клетку сетки (2,5 см; у окон и подоконников на 5080 видно вблизи). Здесь рёбра,
//! чьи концы разного материала, делятся пополам несколько раз; новая точка ставится на
//! поверхность формы и берёт материал ближайшей части. Рёбра с одинаковыми концами не
//! делятся никогда, поэтому соседние треугольники не получают T-стыков и щелей.

use glam::Vec3;
use std::collections::HashMap;

use crate::shape_mesh::{Field3, ShapeMesh, normal_at};

/// Сколько раз делить рёбра границы: клетка 2,5 см → зубец около 3 мм.
pub const BORDER_LEVELS: u32 = 3;

/// Делит рёбра на границе материалов `levels` раз (см. описание файла).
pub fn refine_borders<F: Field3 + ?Sized>(mesh: &mut ShapeMesh, program: &F, levels: u32) {
    let h = mesh.cell * 0.05;
    for _ in 0..levels {
        // Середины рёбер по месту концов: вершины на острых рёбрах поделены по нормалям
        // (`split_normals`), и у соседних треугольников одно ребро — разные номера.
        let key = |p: Vec3| p.to_array().map(f32::to_bits);
        let mut mids: HashMap<([u32; 3], [u32; 3]), u32> = HashMap::new();
        let mut indices = Vec::with_capacity(mesh.indices.len());
        let mut split_any = false;
        let tris: Vec<[u32; 3]> = mesh
            .indices
            .chunks_exact(3)
            .map(|t| [t[0], t[1], t[2]])
            .collect();
        for t in tris {
            let m = t.map(|k| mesh.materials[k as usize]);
            if m[0] == m[1] && m[1] == m[2] {
                indices.extend(t);
                continue;
            }
            split_any = true;
            let mut mid = |a: u32, b: u32, mesh: &mut ShapeMesh| -> Option<u32> {
                if mesh.materials[a as usize] == mesh.materials[b as usize] {
                    return None;
                }
                let (pa, pb) = (mesh.positions[a as usize], mesh.positions[b as usize]);
                let (ka, kb) = (key(pa), key(pb));
                let k = if ka <= kb { (ka, kb) } else { (kb, ka) };
                if let Some(&v) = mids.get(&k) {
                    return Some(v);
                }
                // Середина считается от упорядоченных концов: у обоих треугольников
                // ребра — одна и та же точка до бита.
                let (p0, p1) = if ka <= kb { (pa, pb) } else { (pb, pa) };
                let mut p = (p0 + p1) * 0.5;
                for _ in 0..2 {
                    let d = program.distance(p).0;
                    p -= normal_at(program, p, h) * d;
                }
                if !p.is_finite() {
                    p = (p0 + p1) * 0.5;
                }
                let v = mesh.positions.len() as u32;
                mesh.positions.push(p);
                mesh.normals.push(normal_at(program, p, h));
                mesh.materials.push(program.distance(p).1);
                mids.insert(k, v);
                Some(v)
            };
            let [a, b, c] = t;
            let (ab, bc, ca) = (mid(a, b, mesh), mid(b, c, mesh), mid(c, a, mesh));
            match (ab, bc, ca) {
                (Some(x), Some(y), Some(z)) => {
                    indices.extend([a, x, z, x, b, y, z, y, c, x, y, z]);
                }
                (Some(x), Some(y), None) => indices.extend([x, b, y, a, x, y, a, y, c]),
                (None, Some(y), Some(z)) => indices.extend([y, c, z, b, y, z, b, z, a]),
                (Some(x), None, Some(z)) => indices.extend([z, a, x, c, z, x, c, x, b]),
                (Some(x), None, None) => indices.extend([a, x, c, x, b, c]),
                (None, Some(y), None) => indices.extend([b, y, a, y, c, a]),
                (None, None, Some(z)) => indices.extend([c, z, b, z, a, b]),
                (None, None, None) => indices.extend(t),
            }
        }
        mesh.indices = indices;
        if !split_any {
            break;
        }
    }
}
