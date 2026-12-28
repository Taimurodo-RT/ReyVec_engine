use std::collections::BTreeMap;

use super::*;
use crate::shape3d::compile_parts;

fn fence(params: &str) -> String {
    format!(
        "(format: \"reyvec-recipe\", version: 1, generator: \"забор\", \
         generator_version: 1, seed: 7, params: {{{params}}})"
    )
}

#[test]
fn recipe_reads_and_fills_defaults() {
    let r = RecipeFile::parse(&fence("\"длина\": 6.0, \"калитка\": true")).unwrap();
    let v = r.values().unwrap();
    assert_eq!(v.number("длина"), 6.0);
    assert!(v.flag("калитка"));
    assert_eq!(v.number("высота"), 1.1);
    assert_eq!(v.choice("краска"), "дерево");
}

#[test]
fn recipe_errors_say_what_is_wrong() {
    let err = |text: &str| RecipeFile::parse(text).unwrap_err();
    assert!(err(&fence("\"длинна\": 6.0")).contains("ручки «длинна» нет"));
    assert!(err(&fence("\"длина\": 60.0")).contains("от 1 до 12 м"));
    assert!(err(&fence("\"краска\": \"синяя\"")).contains("зелёная"));
    assert!(err(&fence("\"калитка\": 1.0")).contains("true или false"));
    let text = fence("").replace("generator_version: 1", "generator_version: 9");
    assert!(err(&text).contains("знает версии 1…1"));
    let text = fence("").replace("\"забор\"", "\"дворец\"");
    assert!(err(&text).contains("генератора «дворец» нет, есть: забор"));
}

#[test]
fn same_recipe_same_shape_other_seed_other_shape() {
    let text = fence("\"износ\": 0.8");
    let a = RecipeFile::parse(&text).unwrap().build().unwrap();
    let b = RecipeFile::parse(&text).unwrap().build().unwrap();
    assert_eq!(a, b);
    let c = RecipeFile::parse(&text.replace("seed: 7", "seed: 8"))
        .unwrap()
        .build()
        .unwrap();
    assert_ne!(a.shape, c.shape);
    assert_eq!(a.materials, c.materials);
}

#[test]
fn use_numbers_replace_recipe_params_but_not_materials() {
    let r = RecipeFile::parse(&fence("\"краска\": \"зелёная\"")).unwrap();
    let mut over = BTreeMap::new();
    over.insert("seed".to_string(), 3.0);
    over.insert("калитка".to_string(), 1.0);
    over.insert("краска".to_string(), 2.0);
    let built = r.build_with(&over).unwrap();
    let mut direct = r.clone();
    direct.seed = 3;
    direct.params.insert("калитка".into(), Value::Flag(true));
    direct
        .params
        .insert("краска".into(), Value::Text("белая".into()));
    assert_eq!(built.shape, direct.build().unwrap().shape);
    // Цвета — из рецепта (зелёная), а не из ссылки.
    assert_eq!(built.materials, r.build().unwrap().materials);
    over.insert("краска".to_string(), 7.0);
    assert!(r.build_with(&over).unwrap_err().contains("их 4"));
}

#[test]
fn every_fence_compiles_into_detail_objects() {
    // Самые большие и самые маленькие заборы собираются в программу; большие делятся на
    // детали-предметы (маленький забор из шести деталей остаётся одной программой).
    for (params, split) in [
        (
            "\"длина\": 12.0, \"шаг\": 0.08, \"доска\": 0.06, \"износ\": 1.0, \"калитка\": true",
            true,
        ),
        ("\"длина\": 1.2, \"шаг\": 0.5, \"доска\": 0.3", false),
        ("", true),
    ] {
        let built = RecipeFile::parse(&fence(params)).unwrap().build().unwrap();
        let parts = compile_parts(&built.shape).unwrap();
        assert_eq!(parts.len() > 1, split, "{params}: {} деталей", parts.len());
    }
}

#[test]
fn wear_drops_boards_without_moving_the_rest() {
    let count = |wear: f32| {
        let b = RecipeFile::parse(&fence(&format!("\"износ\": {wear:?}")))
            .unwrap()
            .build()
            .unwrap();
        match b.shape {
            Shape3::Union { shapes, .. } => shapes.len(),
            _ => unreachable!(),
        }
    };
    assert!(count(1.0) < count(0.0));
}

#[test]
fn board_wider_than_pitch_is_an_error() {
    let r = RecipeFile::parse(&fence("\"шаг\": 0.1, \"доска\": 0.2")).unwrap();
    assert!(r.build().unwrap_err().contains("налезут"));
}

fn tree(params: &str, seed: u64) -> Built {
    tree_of(2, params, seed)
}

fn tree_of(version: u32, params: &str, seed: u64) -> Built {
    RecipeFile::parse(&format!(
        "(format: \"reyvec-recipe\", version: 1, generator: \"дерево\", \
         generator_version: {version}, seed: {seed}, params: {{{params}}})"
    ))
    .unwrap()
    .build()
    .unwrap()
}

fn parts_of(b: &Built) -> usize {
    match &b.shape {
        Shape3::Union { shapes, .. } => shapes.len(),
        _ => 1,
    }
}

#[test]
fn turn_to_points_the_y_axis_along_the_direction() {
    use glam::Vec3;
    for d in [
        Vec3::Y,
        Vec3::X,
        Vec3::new(0.3, 0.8, -0.5),
        Vec3::new(-0.7, -0.2, 0.1),
        Vec3::new(0.0, 0.0, -1.0),
    ] {
        let r = crate::shape3d::rotation(tree::turn_to(d)) * Vec3::Y;
        assert!((r - d.normalize()).length() < 1e-4, "{d} → {r}");
    }
}

#[test]
fn every_species_grows_and_fits_the_part_limit() {
    for (version, sp) in [1, 2]
        .into_iter()
        .flat_map(|v| ["дуб", "берёза", "сосна", "ель", "клён"].map(|sp| (v, sp)))
    {
        for (extra, seed) in [
            ("", 1),
            ("\"ветвление\": 3.0, \"ветки\": 12.0, \"листва\": 1.0", 2),
            ("\"ветвление\": 1.0, \"ветки\": 2.0, \"листва\": 0.0", 3),
        ] {
            let b = tree_of(version, &format!("\"порода\": \"{sp}\", {extra}"), seed);
            let n = parts_of(&b);
            assert!(n <= crate::shape3d::SPLIT_MAX_PARTS, "{sp} {extra}: {n}");
            let programs = compile_parts(&b.shape).unwrap();
            // Голая ель — один ствол из пяти отрезков: это одна программа, а не детали.
            let split = n >= crate::shape3d::SPLIT_MIN_PARTS;
            assert_eq!(programs.len() > 1, split, "{sp} {extra}: {n} деталей");
        }
    }
}

#[test]
fn seed_changes_the_tree_and_bare_tree_has_no_leaves() {
    let a = tree("\"порода\": \"дуб\"", 1);
    let b = tree("\"порода\": \"дуб\"", 2);
    assert_ne!(a.shape, b.shape);
    let bare = tree("\"порода\": \"дуб\", \"листва\": 0.0", 1);
    // В версии 1 голое дерево — те же ветки без листвы (в версии 2 у голого веток больше).
    let bare_v1 = tree_of(1, "\"порода\": \"дуб\", \"листва\": 0.0", 1);
    assert!(parts_of(&bare_v1) < parts_of(&tree_of(1, "\"порода\": \"дуб\"", 1)));
    // Голое дерево — только кора (материал 0).
    let text = format!("{:?}", bare.shape);
    assert!(!text.contains("material: 1") && !text.contains("material: 2"));
}

#[test]
fn tree_stays_inside_its_height() {
    // Корень у земли, верх не выше высоты с запасом на листву.
    for sp in ["дуб", "ель", "берёза"] {
        let b = tree(&format!("\"порода\": \"{sp}\", \"высота\": 8.0"), 5);
        let parts = compile_parts(&b.shape).unwrap();
        let d = |x: f32, y: f32, z: f32| {
            parts
                .iter()
                .map(|p| p.distance(glam::Vec3::new(x, y, z)).0)
                .fold(f32::MAX, f32::min)
        };
        let below = d(0.0, -1.0, 0.0);
        assert!(below > 0.5, "{sp}: под землёй {below}");
        let above = d(0.0, 13.0, 0.0);
        assert!(above > 0.5, "{sp}: над деревом {above}");
        let trunk = d(0.0, 0.5, 0.0);
        assert!(trunk < 0.05, "{sp}: ствол у земли {trunk}");
    }
}

#[test]
fn tree_version_two_is_cheaper_and_version_one_stays() {
    // Версия 1 записана в рецептах до замера 5080 и не должна меняться.
    let old = tree_of(1, "\"порода\": \"дуб\"", 1);
    let new = tree_of(2, "\"порода\": \"дуб\"", 1);
    assert_eq!(
        parts_of(&old),
        parts_of(&tree_of(1, "\"порода\": \"дуб\"", 1))
    );
    assert!(
        parts_of(&new) * 2 < parts_of(&old),
        "версия 2: {} деталей, версия 1: {}",
        parts_of(&new),
        parts_of(&old)
    );
    // Голое дерево в версии 2 оставляет больше веток, чем густое: их видно.
    let bare = tree_of(2, "\"порода\": \"дуб\", \"листва\": 0.0", 1);
    assert!(parts_of(&bare) > parts_of(&new) / 2);
}

#[test]
fn tree_version_three_puts_leaves_into_meshes() {
    use crate::mesh3d::{MAX_POSED_TRIANGLES, Mesh3};
    // Фб.2в: в версии 3 купы — сетки (по оттенку), в поле расстояний только кора.
    let v2 = tree_of(2, "\"порода\": \"дуб\"", 1);
    let v3 = tree_of(3, "\"порода\": \"дуб\"", 1);
    assert!(v2.meshes.is_empty() && v2.shadows.is_empty());
    assert!(parts_of(&v3) < parts_of(&v2));
    assert!(!v3.meshes.is_empty());
    for m in &v3.meshes {
        assert!(
            (1..=3).contains(&m.material),
            "материал листвы: {}",
            m.material
        );
        // Вблизи (подробность 3) сетка не упирается в предел треугольников.
        let (near, normals) = m.mesh.clumps_at(3).unwrap();
        let Mesh3::Clumps { spheres, .. } = &m.mesh else {
            panic!("не купы")
        };
        assert_eq!(near.len(), spheres.len() * 1280);
        assert!(near.len() <= MAX_POSED_TRIANGLES);
        assert_eq!(normals.len(), near.len());
    }
    // Тень кроны — невидимые шары; ручкой выключается.
    assert!(!v3.shadows.is_empty());
    let plain = tree_of(3, "\"порода\": \"дуб\", \"тень кроны\": false", 1);
    assert!(plain.shadows.is_empty());
    assert_eq!(plain.meshes, v3.meshes);
    // Ель в версии 3 — ярусы хвои формами, как раньше.
    let spruce = tree_of(3, "\"порода\": \"ель\"", 1);
    assert!(spruce.meshes.is_empty());
}

#[test]
fn clump_detail_grows_near_the_eye() {
    use crate::mesh3d::Mesh3;
    assert_eq!(Mesh3::clumps_detail_for(3.0), 3);
    assert_eq!(Mesh3::clumps_detail_for(15.0), 2);
    assert_eq!(Mesh3::clumps_detail_for(60.0), 1);
}

fn stones(params: &str, seed: u64) -> Built {
    RecipeFile::parse(&format!(
        "(format: \"reyvec-recipe\", version: 1, generator: \"камни\", \
         generator_version: 1, seed: {seed}, params: {{{params}}})"
    ))
    .unwrap()
    .build()
    .unwrap()
}

#[test]
fn every_rock_and_kind_of_stone_builds_on_the_ground() {
    // Фб.7: все сочетания породы и вида строятся, камень лежит на земле (чуть утоплен)
    // и не улетает вверх.
    for rock in ["песчаник", "известняк", "гранит"] {
        for kind in ["валун", "плита", "обломок"] {
            for carried in [0.0, 1.0] {
                let b = stones(
                    &format!(
                        "\"порода\": \"{rock}\", \"вид\": \"{kind}\", \
                         \"обкатанность\": {carried:.1}"
                    ),
                    3,
                );
                assert_eq!(parts_of(&b), 1, "{rock} {kind}");
                assert_eq!(b.materials.len(), 3);
                let (lo, hi) = b.shape.bounds_box().unwrap();
                assert!(lo.y < 0.0 && lo.y > -0.4, "{rock} {kind}: низ {}", lo.y);
                assert!(hi.y > 0.1 && hi.y < 1.5, "{rock} {kind}: верх {}", hi.y);
                // Над серединой камня есть камень, а высоко над ним — пусто.
                assert!(b.shape.distance(glam::Vec3::new(0.0, 0.05, 0.0)) < 0.0);
                assert!(b.shape.distance(glam::Vec3::new(0.0, 3.0, 0.0)) > 0.0);
            }
        }
    }
}

#[test]
fn scattered_stones_keep_the_first_one_and_do_not_pile_up() {
    let one = stones("\"порода\": \"песчаник\"", 4);
    let many = stones(
        "\"порода\": \"песчаник\", \"камней\": 18, \"разброс\": 3",
        4,
    );
    assert_eq!(parts_of(&many), 18);
    let first = |b: &Built| match &b.shape {
        Shape3::Union { shapes, .. } => shapes[0].clone(),
        _ => unreachable!(),
    };
    // Россыпь не меняет первый камень: у мест свой поток случайности.
    assert_eq!(first(&one), first(&many));
    // Остальные лежат в круге «разброса» (с запасом на свой размер).
    let Shape3::Union { shapes, .. } = &many.shape else {
        unreachable!()
    };
    for s in &shapes[1..] {
        let (c, _) = s.bounds().unwrap();
        assert!(
            glam::Vec2::new(c.x, c.z).length() < 3.0 + 1.0,
            "камень в {c}"
        );
    }
    // Другое число случайности — другие камни.
    assert_ne!(
        stones("\"порода\": \"песчаник\"", 5).shape,
        stones("\"порода\": \"песчаник\"", 4).shape
    );
}

#[test]
fn weathering_and_rolling_round_the_stone_edges() {
    // Свежий скол: острые рёбра (шов пересечения тонкий); обкатанный — толстый шов.
    let seam = |b: &Built| -> f32 {
        fn find(s: &Shape3) -> Option<f32> {
            match s {
                Shape3::Intersect { smooth, .. } => Some(*smooth),
                Shape3::Move { shape, .. } | Shape3::Paint { shape, .. } => find(shape),
                Shape3::Union { shapes, .. } => shapes.iter().find_map(find),
                Shape3::Subtract { base, .. } => find(base),
                _ => None,
            }
        }
        find(&b.shape).unwrap()
    };
    let fresh = stones("\"выветривание\": 0, \"обкатанность\": 0", 1);
    let rolled = stones("\"выветривание\": 1, \"обкатанность\": 1", 1);
    assert!(seam(&rolled) > seam(&fresh) * 4.0);
}

/// Номер материала части дерева (первая покраска внутри).
fn part_material(s: &Shape3) -> Option<u32> {
    match s {
        Shape3::Paint { material, .. } => Some(*material),
        Shape3::Move { shape, .. } => part_material(shape),
        _ => None,
    }
}

fn cliff(params: &str) -> Built {
    RecipeFile::parse(&format!(
        "(format: \"reyvec-recipe\", version: 1, generator: \"скала\", \
         generator_version: 1, seed: 4, params: {{{params}}})"
    ))
    .unwrap()
    .build()
    .unwrap()
}

/// Куски сетки скалы (кирпичи под общей покраской).
fn cliff_tiles(b: &Built) -> Vec<std::sync::Arc<crate::brick3d::Brick>> {
    fn walk(s: &Shape3, out: &mut Vec<std::sync::Arc<crate::brick3d::Brick>>) {
        match s {
            Shape3::Brick { brick } => out.push(brick.0.clone()),
            Shape3::Paint { shape, .. } => walk(shape, out),
            Shape3::Union { shapes, .. } => shapes.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&b.shape, &mut out);
    out
}

#[test]
fn every_kind_and_rock_of_cliff_stands_on_the_ground() {
    // Фб.7б: все сочетания вида и породы строятся; внутри у подножия скала, над ней и
    // далеко сбоку — пусто; каждый кусок сетки влезает в картинку видеокарты.
    use glam::Vec3;
    for kind in ["стена", "уступы", "столб"] {
        for rock in ["песчаник", "известняк", "гранит"] {
            let b = cliff(&format!(
                "\"вид\": \"{kind}\", \"порода\": \"{rock}\", \"ширина\": 4.0, \
                 \"высота\": 3.0, \"глубина\": 2.0, \"клетка\": 0.15"
            ));
            let what = format!("{kind} {rock}");
            assert_eq!(b.materials.len(), 1, "{what}");
            let tiles = cliff_tiles(&b);
            assert!(!tiles.is_empty(), "{what}");
            for t in &tiles {
                let [nx, ny, nz] = t.size();
                assert!(nx <= 64 && ny <= 64 && nz <= 64, "{what}: {:?}", t.size());
                assert!(ny * nz <= 2048, "{what}: {:?}", t.size());
            }
            let d = |p: [f32; 3]| b.shape.distance(Vec3::from(p));
            assert!(
                d([0.0, 0.5, -0.3]) < 0.0,
                "{what}: внутри {}",
                d([0.0, 0.5, -0.3])
            );
            assert!(d([0.0, 5.0, 0.0]) > 0.5, "{what}: над скалой");
            assert!(d([6.0, 1.0, 0.0]) > 0.5, "{what}: сбоку");
            assert!(d([0.0, -0.6, 0.0]) > 0.0, "{what}: под землёй пусто");
        }
    }
}

#[test]
fn conifer_trunk_tip_stays_inside_the_crown() {
    // Версия 4 (кадр с 5080, 2026-12-27): у ели голый конец ствола торчал над верхним
    // ярусом и выходил сбоку (ствол изгибался, а ярусы стоят по прямой); у сосны и
    // берёзы — над кроной, потому что на конце ствола нет веток с купами.
    for seed in 1..6 {
        let b = tree_of(
            4,
            "\"порода\": \"ель\", \"изгиб\": 1.0, \"высота\": 8.0",
            seed,
        );
        let Shape3::Union { shapes, .. } = &b.shape else {
            panic!("ель — не набор частей")
        };
        let (mut bark, mut needles) = (f32::MIN, f32::MIN);
        let mut wide = 0.0f32;
        for s in shapes {
            let (lo, hi) = s.bounds_box().unwrap();
            if part_material(s) == Some(0) {
                bark = bark.max(hi.y);
                wide = wide
                    .max(lo.x.abs())
                    .max(hi.x.abs())
                    .max(lo.z.abs())
                    .max(hi.z.abs());
            } else {
                needles = needles.max(hi.y);
            }
        }
        assert!(
            bark < needles - 0.3,
            "ель {seed}: ствол {bark}, хвоя {needles}"
        );
        assert!(wide < 0.5, "ель {seed}: ствол уходит вбок на {wide}");
    }
    for sp in ["сосна", "берёза"] {
        for seed in 1..6 {
            let b = tree_of(4, &format!("\"порода\": \"{sp}\", \"высота\": 8.0"), seed);
            let crown = b
                .meshes
                .iter()
                .flat_map(|m| match &m.mesh {
                    crate::mesh3d::Mesh3::Clumps { spheres, .. } => spheres.clone(),
                    _ => Vec::new(),
                })
                .map(|s| s[1] + s[3])
                .fold(f32::MIN, f32::max);
            let (_, hi) = b.shape.bounds_box().unwrap();
            assert!(
                crown > hi.y,
                "{sp} {seed}: крона до {crown}, ствол до {}",
                hi.y
            );
        }
    }
}

#[test]
fn cliff_field_is_not_steeper_than_distance() {
    // Фб.7б: в сетке скалы снаружи наклон поля вдоль осей не больше 1 (без поправки у
    // трещин — до 9): лучу не проскочить внутрь, где поле ровное и нормаль —
    // «не число» (свечение размазывало его в чёрный прямоугольник).
    let b =
        cliff("\"вид\": \"уступы\", \"порода\": \"известняк\", \"трещины\": 10.0, \"клетка\": 0.1");
    let mut worst = 0.0f32;
    for t in cliff_tiles(&b) {
        let [nx, ny, nz] = t.size().map(|s| s as usize);
        let v = |i: usize, j: usize, k: usize| {
            crate::layer_field::half_to_f32(t.values[i + nx * (j + ny * k)])
        };
        let cell = t.cell;
        for k in 0..nz {
            for j in 0..ny {
                for i in 1..nx {
                    // Важна только сторона снаружи: оттуда идут лучи.
                    let (a, c) = (v(i - 1, j, k), v(i, j, k));
                    if a.max(c) > 0.0 {
                        worst = worst.max((c - a).abs() / cell);
                    }
                }
            }
        }
    }
    assert!(worst < 1.01, "наклон {worst}");
}

#[test]
fn cliff_with_brick_bounds_measures_like_without() {
    // Границы частей у кирпичей скалы (замер 5080: шаг луча читал все куски): программа
    // с границами считает то же, что без них, — зеркало на процессоре при пропуске части
    // проходит мимо её кирпичей и берёт следующие по порядку правильно.
    use crate::shape3d::{Shape3, compile_with};
    let text = r#"(format: "reyvec-recipe", version: 1, generator: "скала",
        generator_version: 1, seed: 2,
        params: {"вид": "уступы", "порода": "известняк", "ширина": 7.0, "высота": 4.5,
                 "глубина": 5.0, "слой": 0.35, "трещины": 7.0, "клетка": 0.07})"#;
    let built = super::RecipeFile::parse(text)
        .unwrap()
        .build_with(&Default::default())
        .unwrap();
    fn mark(s: &Shape3, slot: &mut u32) {
        match s {
            Shape3::Brick { brick } => {
                brick.0.set_texture(*slot);
                *slot += 1;
            }
            Shape3::Union { shapes, .. } => shapes.iter().for_each(|s| mark(s, slot)),
            Shape3::Paint { shape, .. } => mark(shape, slot),
            _ => {}
        }
    }
    mark(&built.shape, &mut 1);
    let bounds = compile_with(&built.shape, true).unwrap();
    let whole = compile_with(&built.shape, false).unwrap();
    assert!(bounds.words.len() > whole.words.len(), "границ нет");
    let mut skipped = 0;
    for i in 0..400 {
        let t = i as f32;
        let p = glam::Vec3::new(
            (t * 0.37).sin() * 5.0,
            2.5 + (t * 0.53).cos() * 3.0,
            (t * 0.71).sin() * 4.0,
        );
        let (a, n) = bounds.distance_counted(p);
        let (b, m) = whole.distance_counted(p);
        skipped += m - n;
        // Где часть пропущена, на стеке её шар (не меньше итога): итог тот же.
        assert!((a.0 - b.0).abs() < 1e-5, "{p}: {} и {}", a.0, b.0);
        assert_eq!(
            bounds.part_at(p).is_some(),
            whole.part_at(p).is_some(),
            "{p}"
        );
    }
    assert!(skipped > 0, "ни одна часть не пропущена");
    // В сцене каждый кусок — своя деталь-предмет: луч читает только куски рядом.
    let parts = crate::shape3d::compile_parts(&built.shape).unwrap();
    assert!(parts.len() > 4, "кусков у уступов: {}", parts.len());
    for i in 0..200 {
        let t = i as f32;
        let p = glam::Vec3::new(
            (t * 0.41).sin() * 4.0,
            2.0 + (t * 0.29).cos() * 2.5,
            (t * 0.67).sin() * 3.0,
        );
        let split = parts
            .iter()
            .map(|q| q.distance(p).0)
            .fold(f32::MAX, f32::min);
        assert!((split - whole.distance(p).0).abs() < 1e-5, "{p}");
    }
}

#[test]
fn cliff_program_measures_like_its_shape_and_meshes() {
    // Скала — куски-кирпичи, а картинки им грузит видеокарта: без неё обычная программа
    // пишет кирпич точкой, и физика не строила сетку столкновений скалы у воды.
    // Программа для процессора считает кирпичи по их числам.
    let b = cliff("\"вид\": \"стена\", \"ширина\": 12, \"высота\": 5.5");
    let program = crate::shape3d::compile_cpu(&b.shape).unwrap();
    for p in [
        glam::Vec3::new(0.0, 2.0, 0.0),
        glam::Vec3::new(-5.0, 1.0, 0.5),
        glam::Vec3::new(5.5, 4.0, -0.5),
        glam::Vec3::new(3.0, 6.5, 2.0),
    ] {
        let want = b.shape.distance(p);
        let got = program.distance(p).0;
        assert!(
            (want - got).abs() < 0.02,
            "{p}: форма {want}, программа {got}"
        );
    }
    let settings = crate::shape_mesh::MeshSettings {
        max_cell: 0.05,
        min_cells: 10,
        max_samples: 100_000,
        max_error: 0.01,
    };
    assert!(crate::shape_mesh::mesh_program(&program, &settings).is_some());
}
