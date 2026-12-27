//! Способности (Иг.2): строки таблицы `sposobnosti` демо, сделанные героем в витрине
//! «Огненный рывок».

use super::*;
use crate::world::skills::{Asked, Caster};

fn vitrina() -> SceneWorld {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("sposobnosti-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

fn run(w: &mut SceneWorld, from: f64, seconds: f64) -> f64 {
    let mut t = from;
    for _ in 0..(seconds * 60.0).round() as usize {
        t += 1.0 / 60.0;
        w.update_at(t);
    }
    t
}

fn ask(w: &mut SceneWorld, action: &str) {
    w.world_mut()
        .get_resource_or_insert_with(Asked::default)
        .0
        .push(action.to_owned());
}

fn hero_to(w: &mut SceneWorld, x: f64) {
    let world = w.world_mut();
    let mut q = world.query::<&mut crate::world::Player>();
    let mut p = q.iter_mut(world).next().unwrap();
    p.body.pos[0] = x;
    p.body.vel = [0.0, 0.0];
}

fn mana(w: &mut SceneWorld) -> f64 {
    let world = w.world_mut();
    let mut q = world.query::<&Caster>();
    q.iter(world).next().unwrap().mana
}

fn dummy_hp(w: &mut SceneWorld) -> u32 {
    let e = w.find("чучело").unwrap();
    w.world_mut()
        .get::<crate::world::Target>(e)
        .unwrap()
        .dummy
        .hp
}

fn label(w: &mut SceneWorld, name: &str) -> String {
    w.debug_view()
        .labels
        .into_iter()
        .map(|l| l.1)
        .find(|l| l.starts_with(name))
        .unwrap_or_default()
}

/// Огненный рывок рядом с чучелом: мана 6 → 3, чучелу удар, герой делает рывок, хотя
/// умение рывка закрыто; сразу второй раз — перезарядка; через секунду — можно.
#[test]
fn the_fire_dash_costs_mana_hits_and_dashes() {
    let mut w = vitrina();
    let mut t = run(&mut w, 0.0, 0.2);
    hero_to(&mut w, -1.3);
    t = run(&mut w, t, 0.05);
    assert_eq!(dummy_hp(&mut w), 2);
    ask(&mut w, "ogon");
    t = run(&mut w, t, 1.0 / 60.0);
    assert!((mana(&mut w) - 3.0).abs() < 0.05, "мана {}", mana(&mut w));
    assert_eq!(dummy_hp(&mut w), 1, "огонь задел чучело");
    let dashing = {
        let world = w.world_mut();
        let mut q = world.query::<&crate::world::Player>();
        q.iter(world).next().unwrap().body.dashing
    };
    t = run(&mut w, t, 1.0 / 60.0);
    let moved = {
        let world = w.world_mut();
        let mut q = world.query::<&crate::world::Player>();
        let p = q.iter(world).next().unwrap();
        p.body.dashing || dashing
    };
    assert!(moved, "рывок при закрытом умении");
    ask(&mut w, "ogon");
    t = run(&mut w, t, 1.0 / 60.0);
    assert!(
        mana(&mut w) < 3.2,
        "перезарядка: маны не убыло, {}",
        mana(&mut w)
    );
    t = run(&mut w, t, 1.0);
    let before = mana(&mut w);
    ask(&mut w, "ogon");
    run(&mut w, t, 1.0 / 60.0);
    assert!(mana(&mut w) < before - 2.9, "после перезарядки снова можно");
}

/// Огонь способности поджигает деревянную баррикаду, мороз замораживает лужу.
#[test]
fn fire_and_frost_reach_the_materials() {
    let mut w = vitrina();
    let mut t = run(&mut w, 0.0, 0.2);
    hero_to(&mut w, 0.05);
    t = run(&mut w, t, 0.05);
    ask(&mut w, "ogon");
    t = run(&mut w, t, 1.8);
    let b = label(&mut w, "баррикада");
    assert!(b.contains("горит"), "{b}");
    hero_to(&mut w, 1.6);
    t = run(&mut w, t, 0.05);
    ask(&mut w, "moroz");
    run(&mut w, t, 2.6);
    let l = label(&mut w, "лужа");
    assert!(l.contains("замёрз"), "{l}");
}

/// Лечение нужно `item.trava`: без травы не работает, с ней — плюс сердце.
#[test]
fn healing_needs_the_herb() {
    let mut w = vitrina();
    let mut t = run(&mut w, 0.0, 0.2);
    let set_hp = |w: &mut SceneWorld, hp: u32| {
        let world = w.world_mut();
        let mut q = world.query::<&mut crate::world::Player>();
        q.iter_mut(world).next().unwrap().health.hp = hp;
    };
    let hp = |w: &mut SceneWorld| {
        let world = w.world_mut();
        let mut q = world.query::<&crate::world::Player>();
        q.iter(world).next().unwrap().health.hp
    };
    set_hp(&mut w, 1);
    ask(&mut w, "lechit");
    t = run(&mut w, t, 1.0 / 60.0);
    assert_eq!(hp(&mut w), 1, "без травы");
    {
        let p = w.progress();
        let mut m = reyvec_script::lock_progress(&p);
        let _ = m.add(reyvec_script::Layer::Game, "item.trava", 1.0);
    }
    ask(&mut w, "lechit");
    run(&mut w, t, 1.0 / 60.0);
    assert_eq!(hp(&mut w), 2, "с травой");
}
