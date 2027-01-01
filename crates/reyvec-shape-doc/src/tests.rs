//! Документ модели: перевод старых моделей в стопку без изменения поля, запись и чтение,
//! команды и отмена.

use std::path::{Path, PathBuf};

use glam::Vec3;
use reyvec_sdf::shape_model::{ModelFile, ModelStyle};
use reyvec_sdf::shape3d::compile_with;
use reyvec_sdf::{Edit, EditOp, Shape3};

use super::*;

/// Маленький повторяемый генератор.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.next() * n as f32) as usize).min(n.saturating_sub(1))
    }
}

/// Все модели репозитория (`scenes/3d/models`, вместе со стендом IsoClay) и образцы
/// старых форматов редактора (`apps/editor/testdata/formats`).
fn repo_models() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(list) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in list.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.to_string_lossy().ends_with(".rshape")
                || path.to_string_lossy().ends_with(".shape.ron")
            {
                out.push(path);
            }
        }
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut out = Vec::new();
    walk(&repo.join("scenes/3d/models"), &mut out);
    walk(&repo.join("apps/editor/testdata/formats"), &mut out);
    out.sort();
    out
}

/// Сравнить поле двух форм в точках вокруг модели: расстояние по дереву, а где форма
/// собирается в программу — ещё расстояние и материал программы.
fn same_field(name: &str, want: &Shape3, got: &Shape3) {
    let (lo, hi) = want.bounds_box().expect("у модели есть границы");
    let pad = Vec3::splat(0.1);
    let (lo, hi) = (lo - pad, hi + pad);
    let programs = compile_with(want, false)
        .ok()
        .zip(compile_with(got, false).ok());
    let mut rng = Rng(777);
    for _ in 0..3000 {
        let p = Vec3::new(
            rng.range(lo.x, hi.x),
            rng.range(lo.y, hi.y),
            rng.range(lo.z, hi.z),
        );
        let (a, b) = (want.distance(p), got.distance(p));
        assert!((a - b).abs() < 1e-4, "{name}: в {p} дерево {a}, стопка {b}");
        if let Some((pa, pb)) = &programs {
            let (da, ma) = pa.distance(p);
            let (db, mb) = pb.distance(p);
            assert!((da - db).abs() < 1e-4, "{name}: программа {da} и {db}");
            // Материал на самой поверхности при равенстве расстояний может уйти к соседу.
            if da.abs() > 1e-3 && (da - db).abs() < 1e-6 {
                assert_eq!(ma, mb, "{name}: материал в {p}");
            }
        }
    }
}

#[test]
fn old_models_become_stacks_with_the_same_field() {
    let models = repo_models();
    assert!(models.len() >= 10, "моделей нашлось {}", models.len());
    for path in models {
        let name = path.display().to_string();
        let text = std::fs::read_to_string(&path).unwrap();
        let file = ModelFile::parse(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        let doc = ShapeDoc::parse(&text).unwrap();
        assert!(!doc.edits().is_empty(), "{name}: пустая стопка");
        same_field(&name, &file.shape, &doc.shape());

        // Номера разные и меньше следующего свободного.
        let mut ids: Vec<u32> = doc.edits().iter().map(|e| e.id).collect();
        assert!(ids.iter().all(|&id| id > 0 && id < doc.state().next_id));
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), doc.edits().len(), "{name}: повтор номера");
    }
}

#[test]
fn written_file_reads_back_the_same() {
    for path in repo_models() {
        let name = path.display().to_string();
        let text = std::fs::read_to_string(&path).unwrap();
        let doc = ShapeDoc::parse(&text).unwrap();
        let written = doc.text();
        let again = ShapeDoc::parse(&written)
            .unwrap_or_else(|e| panic!("{name}: записанное не читается: {e}\n{written}"));
        assert_eq!(again.state(), doc.state(), "{name}: стопка после записи");
        assert_eq!(again.materials(), doc.materials(), "{name}: материалы");
        // Второй круг даёт тот же текст.
        assert_eq!(again.text(), written, "{name}: текст не устоялся");
        // Комментарии в начале файла остались.
        let first = text.lines().next().unwrap_or_default();
        if first.trim_start().starts_with("//") {
            assert!(written.starts_with(first), "{name}: потерялась шапка");
        }
    }
}

fn plain_doc() -> ShapeDoc {
    ShapeDoc::parse(
        r##"// Проба.
(
    format: "reyvec-shape",
    version: 2,
    materials: [(name: "камень", color: "#808080")],
    shape: Stack(edits: [
        (name: "основа", shape: Sphere(radius: 0.5)),
        (op: Cut, smooth: 0.05, shape: Box(size: (0.3, 0.3, 0.3))),
    ]),
)
"##,
    )
    .unwrap()
}

/// Случайная команда над документом (иногда заведомо ошибочная).
fn random_command(rng: &mut Rng, doc: &ShapeDoc) -> Command {
    let edits = doc.edits();
    let id = if edits.is_empty() || rng.next() < 0.05 {
        9999
    } else {
        edits[rng.below(edits.len())].id
    };
    match rng.below(9) {
        0 | 1 => Command::Insert {
            at: rng.below(edits.len() + 2),
            edit: Edit::with(
                EditOp::Add,
                rng.range(0.0, 0.1),
                Shape3::Sphere {
                    radius: rng.range(0.1, 0.4),
                }
                .placed([rng.range(-0.5, 0.5), 0.0, 0.0], [0.0; 3]),
            ),
        },
        2 => Command::Remove { id },
        3 => Command::Move {
            id,
            to: rng.below(edits.len() + 1),
        },
        4 => Command::SetOp {
            id,
            op: [EditOp::Add, EditOp::Cut, EditOp::Keep][rng.below(3)],
        },
        5 => Command::SetSmooth {
            id,
            smooth: rng.range(-0.05, 0.2),
        },
        6 => Command::SetHidden {
            id,
            hidden: rng.next() < 0.5,
        },
        7 => Command::Rename {
            id,
            name: format!("слой {}", rng.below(100)),
        },
        _ => Command::SetStyle(if rng.next() < 0.5 {
            ModelStyle::Smooth
        } else {
            ModelStyle::Faceted
        }),
    }
}

#[test]
fn undo_all_returns_to_the_start_and_redo_to_the_end() {
    let mut doc = plain_doc();
    let start = doc.state().clone();
    let mut rng = Rng(4242);
    let mut done = 0;
    for _ in 0..1000 {
        let cmd = random_command(&mut rng, &doc);
        let before = doc.state().clone();
        match doc.apply(cmd) {
            Ok(_) => done += 1,
            // Ошибочная команда ничего не меняет.
            Err(_) => assert_eq!(doc.state(), &before),
        }
    }
    assert!(done > 500, "выполнено только {done}");
    assert!(doc.dirty);
    let end = doc.state().clone();
    let mut undone = 0;
    while doc.undo() {
        undone += 1;
    }
    assert_eq!(undone, done.min(MAX_UNDO));
    if done <= MAX_UNDO {
        assert_eq!(doc.state(), &start);
    }
    while doc.redo() {}
    assert_eq!(doc.state(), &end);
}

#[test]
fn undo_keeps_at_most_max_snapshots() {
    let mut doc = plain_doc();
    let id = doc.edits()[0].id;
    for k in 0..MAX_UNDO + 20 {
        doc.apply(Command::Rename {
            id,
            name: format!("{k}"),
        })
        .unwrap();
    }
    let mut undone = 0;
    while doc.undo() {
        undone += 1;
    }
    assert_eq!(undone, MAX_UNDO);
    assert_eq!(doc.edits()[0].name, "19");
}

#[test]
fn drag_is_one_undo_and_empty_drag_is_none() {
    let mut doc = plain_doc();
    let start = doc.state().clone();
    let id = doc.edits()[1].id;
    doc.begin_group();
    for k in 1..=30 {
        doc.apply(Command::SetSmooth {
            id,
            smooth: k as f32 * 0.01,
        })
        .unwrap();
    }
    doc.end_group();
    assert!(doc.undo());
    assert_eq!(doc.state(), &start);
    assert!(!doc.can_undo());

    doc.begin_group();
    doc.end_group();
    assert!(
        !doc.can_undo(),
        "пустое перетаскивание не попадает в отмену"
    );

    // Новая команда после отмены стирает повтор.
    assert!(doc.redo());
    assert!(doc.undo());
    doc.apply(Command::SetHidden { id, hidden: true }).unwrap();
    assert!(!doc.can_redo());
}

#[test]
fn ids_survive_moves_and_new_edits_get_fresh_ones() {
    let mut doc = plain_doc();
    let ids: Vec<u32> = doc.edits().iter().map(|e| e.id).collect();
    assert_eq!(ids, [1, 2]);
    doc.apply(Command::Move { id: 1, to: 1 }).unwrap();
    assert_eq!(doc.edits()[1].id, 1);
    let new = doc
        .apply(Command::Insert {
            at: 0,
            edit: Edit::add(Shape3::Sphere { radius: 0.2 }),
        })
        .unwrap();
    assert_eq!(new, 3);
    doc.apply(Command::Remove { id: 3 }).unwrap();
    // Номер удалённой правки не выдаётся снова.
    let again = doc
        .apply(Command::Insert {
            at: 0,
            edit: Edit::add(Shape3::Sphere { radius: 0.2 }),
        })
        .unwrap();
    assert_eq!(again, 4);
    // И после записи и чтения.
    let read = ShapeDoc::parse(&doc.text()).unwrap();
    assert_eq!(read.state().next_id, 5);
    assert_eq!(read.index_of(4), Some(0));
}

#[test]
fn missing_and_repeated_ids_are_replaced() {
    let mut edits = vec![
        Edit::add(Shape3::Sphere { radius: 0.1 }),
        Edit::add(Shape3::Sphere { radius: 0.2 }),
        Edit::add(Shape3::Sphere { radius: 0.3 }),
        Edit::add(Shape3::Sphere { radius: 0.4 }),
    ];
    edits[0].id = 7;
    edits[2].id = 7;
    let next = assign_ids(&mut edits, 3);
    let ids: Vec<u32> = edits.iter().map(|e| e.id).collect();
    assert_eq!(ids, [7, 8, 9, 10]);
    assert_eq!(next, 11);
}

#[test]
fn bad_commands_are_refused() {
    let mut doc = plain_doc();
    let before = doc.state().clone();
    assert_eq!(
        doc.apply(Command::Remove { id: 50 }),
        Err(DocError::NoEdit(50))
    );
    assert_eq!(
        doc.apply(Command::Move { id: 1, to: 2 }),
        Err(DocError::BadPlace(2))
    );
    assert_eq!(
        doc.apply(Command::Insert {
            at: 3,
            edit: Edit::add(Shape3::Sphere { radius: 0.1 }),
        }),
        Err(DocError::BadPlace(3))
    );
    assert_eq!(doc.state(), &before);
    assert!(!doc.can_undo());
    assert!(!doc.dirty);
}

#[test]
fn chain_opens_as_layers_with_names() {
    let tree = Shape3::Paint {
        material: 1,
        shape: Box::new(Shape3::Subtract {
            base: Box::new(Shape3::Union {
                shapes: vec![
                    Shape3::Sphere { radius: 0.5 },
                    Shape3::Box {
                        size: [0.2, 0.8, 0.2],
                        round: 0.0,
                    },
                ],
                smooth: 0.05,
            }),
            cut: vec![Shape3::Cylinder {
                height: 1.0,
                radius: 0.1,
                round: 0.0,
            }],
            smooth: 0.0,
        }),
    };
    let edits = to_stack(&tree);
    let ops: Vec<EditOp> = edits.iter().map(|e| e.op).collect();
    assert_eq!(ops, [EditOp::Add, EditOp::Add, EditOp::Cut]);
    let names: Vec<&str> = edits.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Шар", "Коробка", "Цилиндр"]);
    assert!(
        edits
            .iter()
            .all(|e| matches!(e.shape, Shape3::Paint { material: 1, .. }))
    );
    same_field("цепочка", &tree, &Shape3::Stack { edits });
}

#[test]
fn colours_are_commands_with_undo() {
    use reyvec_sdf::material_file::{Color3, MaterialEntry};
    let mut doc = plain_doc();
    let copper = MaterialEntry {
        name: "медь".into(),
        color: Color3::Hex("#b87333".into()),
        glow: 0.0,
        grid: false,
        shine: 0.5,
        rough: 0.3,
        solid: None,
        relief: None,
    };
    let i = doc.apply(Command::AddMaterial(copper.clone())).unwrap();
    assert_eq!(i, 1);
    let mut darker = copper.clone();
    darker.color = Color3::Hex("#8a5530".into());
    doc.apply(Command::SetMaterial {
        index: 1,
        material: darker.clone(),
    })
    .unwrap();
    assert_eq!(
        doc.apply(Command::SetMaterial {
            index: 9,
            material: darker.clone(),
        }),
        Err(DocError::NoMaterial(9))
    );
    let read = ShapeDoc::parse(&doc.text()).unwrap();
    assert_eq!(read.materials()[1], darker);
    assert!(doc.undo());
    assert_eq!(doc.materials()[1], copper);
    assert!(doc.undo());
    assert_eq!(doc.materials().len(), 1);
}
