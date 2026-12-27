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
