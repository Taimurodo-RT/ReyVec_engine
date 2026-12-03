//! Плитки 3D в сцене (10.24): уровень `tiles3d:` из файла раскрывается в неподвижные
//! предметы — по предмету на плитку со стенами (коробки стен и пола) и по предмету на
//! ряд целых плиток пола (соседние полы слиты: меньше предметов в кадре). Вид плитки
//! выбирает [`reyvec_terrain::Tiles3`] по четырём узлам вокруг неё.

use reyvec_terrain::{TileKind, Tiles3, Tiles3Desc, tile_boxes};

use crate::shape3d::{Bob, Circle, Shape3};
use crate::space_file::{MaterialEntry, ObjectEntry};

/// Больше предметов из плиток не бывает.
pub const MAX_TILE_OBJECTS: usize = 6000;

fn boxed(at: [f32; 3], size: [f32; 3]) -> Shape3 {
    Shape3::Move {
        at,
        turn: [0.0; 3],
        scale: 1.0,
        shape: Box::new(Shape3::Box { size, round: 0.0 }),
    }
}

fn union(mut shapes: Vec<Shape3>) -> Shape3 {
    if shapes.len() == 1 {
        shapes.pop().unwrap()
    } else {
        Shape3::Union {
            shapes,
            smooth: 0.0,
        }
    }
}

fn object(name: String, material: &str, at: [f32; 3], shape: Shape3) -> ObjectEntry {
    ObjectEntry {
        name,
        material: material.to_string(),
        at,
        turn: [0.0; 3],
        shape,
        bob: Bob::default(),
        circle: Circle::default(),
        spin: [0.0; 3],
        body: None,
        button: None,
        door: None,
        wires: Vec::new(),
        belt: None,
        motor: None,
        hinge: None,
        script: None,
    }
}

/// Предметы плиточного уровня.
pub fn tile_objects(
    desc: &Tiles3Desc,
    materials: &[MaterialEntry],
) -> Result<Vec<ObjectEntry>, String> {
    let tiles = Tiles3::new(desc)?;
    let find = |name: &str| {
        materials
            .iter()
            .position(|m| m.name == name)
            .ok_or_else(|| format!("плитки: нет материала «{name}»"))
    };
    find(&desc.wall.material)?;
    let floor_material = find(&desc.floor.material)? as u32;
    let (cell, ft, wt) = (desc.cell, desc.floor.thick, desc.wall.thick);
    let height = desc.storey - ft;
    let mut out = Vec::new();
    // Целые полы — рядами вдоль x: (этаж, j) → отрезки i.
    let mut full: Vec<(usize, i32, i32)> = Vec::new();
    // Целые крыши — так же.
    let mut full_roof: Vec<(usize, i32, i32)> = Vec::new();
    for t in tiles.tiles() {
        let roof = tiles.roof_mask(t.storey, t.i, t.j);
        if t.kind == TileKind::Full {
            full.push((t.storey, t.j, t.i));
            if roof == 0b1111 {
                full_roof.push((t.storey, t.j, t.i));
            } else if roof != 0 {
                let r = tile_boxes(roof, cell, wt, height, ft);
                let at = tiles.tile_center(t.i, t.j, t.storey);
                let shapes = r
                    .floor
                    .iter()
                    .map(|(c, s)| boxed([c[0], c[1] + desc.storey, c[2]], *s))
                    .collect();
                out.push(object(
                    format!("крыша {}:{},{}", t.storey + 1, t.i, t.j),
                    &desc.wall.material,
                    at,
                    union(shapes),
                ));
            }
            continue;
        }
        let b = tile_boxes(t.mask, cell, wt, height, ft);
        let mut shapes: Vec<Shape3> = b.walls.iter().map(|(c, s)| boxed(*c, *s)).collect();
        if roof != 0 {
            let r = tile_boxes(roof, cell, wt, height, ft);
            shapes.extend(
                r.floor
                    .iter()
                    .map(|(c, s)| boxed([c[0], c[1] + desc.storey, c[2]], *s)),
            );
        }
        if !b.floor.is_empty() {
            shapes.push(Shape3::Paint {
                material: floor_material,
                shape: Box::new(union(b.floor.iter().map(|(c, s)| boxed(*c, *s)).collect())),
            });
        }
        out.push(object(
            format!("плитка {}:{},{}", t.storey + 1, t.i, t.j),
            &desc.wall.material,
            tiles.tile_center(t.i, t.j, t.storey),
            union(shapes),
        ));
    }
    // Ряды целых плиток: одна длинная коробка на отрезок.
    for (list, roof) in [(full, false), (full_roof, true)] {
        let mut k = 0;
        while k < list.len() {
            let (storey, j, i0) = list[k];
            let mut n = 1;
            while k + n < list.len() && list[k + n] == (storey, j, i0 + n as i32) {
                n += 1;
            }
            let a = tiles.tile_center(i0, j, storey);
            let b = tiles.tile_center(i0 + n as i32 - 1, j, storey);
            let y = if roof {
                desc.storey - 0.5 * ft
            } else {
                -0.5 * ft
            };
            let (name, material) = if roof {
                ("крыша", &desc.wall.material)
            } else {
                ("пол", &desc.floor.material)
            };
            out.push(object(
                format!("{name} {}:{i0}…{},{j}", storey + 1, i0 + n as i32 - 1),
                material,
                [0.5 * (a[0] + b[0]), a[1], a[2]],
                boxed([0.0, y, 0.0], [n as f32 * cell, ft, cell]),
            ));
            k += n;
        }
    }
    if out.len() > MAX_TILE_OBJECTS {
        return Err(format!(
            "плитки: {} предметов, больше {MAX_TILE_OBJECTS}",
            out.len()
        ));
    }
    Ok(out)
}
