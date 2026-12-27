//! Режиссёр событий (Сц.5): предмет с `director` делает случайные события из таблицы
//! «Данных» по весам, паузам и условиям памяти.

use super::*;

fn dvor() -> SceneWorld {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("dvor-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

/// Сцена в папке витрины (там таблица sobytiya демо) с предметами `nodes`.
fn scene(nodes: &str) -> Result<SceneWorld, String> {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = format!(
        r##"(format: "reyvec-scene", version: 1, nodes: [
            (name: "герой", at: (-1.8, -0.5), player: (size: (0.14, 0.28))),
            (name: "пол", solids: [(at: (0.0, -0.88), size: (4.4, 0.2))]),
            {nodes}
        ])"##
    );
    let file = SceneFile::parse_in(&text, Some(dir)).map_err(|e| e.to_string())?;
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
        .map_err(|e| e.to_string())
}

/// Секунды игры шагами по 1/60; каждое новое событие режиссёра — в `seen`.
fn watch(w: &mut SceneWorld, from: f64, seconds: f64, seen: &mut Vec<(f64, String)>) -> f64 {
    let mut t = from;
    for _ in 0..(seconds * 60.0).round() as usize {
        t += 1.0 / 60.0;
        w.update_at(t);
        let world = w.world_mut();
        let mut q = world.query::<&crate::world::director::Director>();
        if let Some(d) = q.iter(world).next()
            && let Some(last) = d.log.last()
            && seen.last() != Some(last)
        {
            seen.push(last.clone());
        }
    }
    t
}

/// Две минуты во дворе: событий примерно по одному в 3–6 секунд, одно и то же подряд
/// не бывает, пауза каждого соблюдена, торговец — только после грозы. Тот же двор
/// второй раз — те же события в те же секунды.
#[test]
fn the_yard_director_keeps_weights_pauses_and_conditions() {
    let mut w = dvor();
    let mut seen = Vec::new();
    watch(&mut w, 0.0, 120.0, &mut seen);
    assert!(
        (18..=40).contains(&seen.len()),
        "{} событий: {seen:?}",
        seen.len()
    );
    for pair in seen.windows(2) {
        assert_ne!(pair[0].1, pair[1].1, "подряд одно и то же: {seen:?}");
    }
    let pause = |name: &str| match name {
        "Гроза" => 12.0,
        "Ворона" => 8.0,
        "Ветер" => 10.0,
        "Молния" => 20.0,
        "Торговец" => 25.0,
        other => panic!("нет такого события: {other}"),
    };
    for (i, (t, name)) in seen.iter().enumerate() {
        if let Some((was, _)) = seen[..i].iter().rev().find(|(_, n)| n == name) {
            assert!(
                t - was >= pause(name) - 1e-6,
                "«{name}» через {} с",
                t - was
            );
        }
    }
    let first_storm = seen
        .iter()
        .position(|(_, n)| n == "Гроза")
        .expect("была гроза");
    assert!(
        seen[..first_storm].iter().all(|(_, n)| n != "Торговец"),
        "торговец до грозы: {seen:?}"
    );
    let crows = seen.iter().filter(|(_, n)| n == "Ворона").count();
    let bolts = seen.iter().filter(|(_, n)| n == "Молния").count();
    assert!(crows > bolts, "вес вороны 3, молнии 1: {seen:?}");
    let progress = w.progress();
    let memory = reyvec_script::lock_progress(&progress);
    let storms = seen.iter().filter(|(_, n)| n == "Гроза").count();
    assert_eq!(
        memory.number("dvor.grozy"),
        storms as f64,
        "гроза пишется в память"
    );
    drop(memory);

    let mut again = Vec::new();
    watch(&mut dvor(), 0.0, 120.0, &mut again);
    assert_eq!(seen, again, "тот же двор — те же события");
}

/// Событие с `dolgo` отменяется: ворона показалась и через 4 секунды спряталась,
/// гроза полила стог и кончилась.
#[test]
fn an_event_ends_after_its_time() {
    let mut w = dvor();
    let mut seen = Vec::new();
    let mut t = 0.0;
    while !seen.iter().any(|(_, n)| n == "Ворона") {
        assert!(t < 60.0, "за минуту ни одной вороны: {seen:?}");
        t = watch(&mut w, t, 0.25, &mut seen);
    }
    assert_eq!(w.is_hidden("ворона"), Some(false), "прилетела");
    let at = seen.iter().find(|(_, n)| n == "Ворона").unwrap().0;
    t = watch(&mut w, t, at + 4.3 - t, &mut seen);
    assert_eq!(w.is_hidden("ворона"), Some(true), "улетела через 4 с");
    while !seen.iter().any(|(_, n)| n == "Гроза") {
        assert!(t < 90.0, "за полторы минуты ни одной грозы: {seen:?}");
        t = watch(&mut w, t, 0.25, &mut seen);
    }
    watch(&mut w, t, 1.5, &mut seen);
    let labels: Vec<String> = w.debug_view().labels.into_iter().map(|l| l.1).collect();
    assert!(
        labels
            .iter()
            .any(|l| l.starts_with("стог:") && l.contains("мокр")),
        "стог намок под грозой: {labels:?}"
    );
}

/// Ошибки сборки говорят, что не так: нет таблицы, нет цели, цель не подходит.
#[test]
fn director_mistakes_are_explained() {
    let e = scene(r##"(name: "р", director: (table: "netu"))"##)
        .err()
        .unwrap();
    assert!(
        e.contains("таблицы событий «netu» нет") && e.contains("sobytiya"),
        "{e}"
    );
    let e = scene(r##"(name: "р", director: (table: "sobytiya"))"##)
        .err()
        .unwrap();
    assert!(
        e.contains("событие «groza»: нет предмета") || e.contains("событие «groza»"),
        "{e}"
    );
    let e = scene(r##"(name: "р", director: (table: "sobytiya", every: (0.0, 2.0)))"##)
        .err()
        .unwrap();
    assert!(e.contains("every"), "{e}");
}

/// F6 подписывает режиссёра: что было и когда следующее.
#[test]
fn the_debug_view_tells_the_last_event() {
    let mut w = dvor();
    let mut seen = Vec::new();
    watch(&mut w, 0.0, 8.0, &mut seen);
    assert!(!seen.is_empty());
    let view = w.debug_view();
    let label = view
        .labels
        .iter()
        .find(|(_, t)| t.starts_with("режиссёр двора:"))
        .map(|(_, t)| t.clone())
        .expect("подпись режиссёра");
    assert!(
        label.contains(&format!("было «{}»", seen.last().unwrap().1)),
        "{label}"
    );
    assert!(label.contains("следующее через"), "{label}");
}

/// Сохранение помнит режиссёра: после загрузки в новом мире события идут те же и в
/// те же секунды, что без сохранения, и отмена начатого события не теряется.
#[test]
fn the_director_survives_save_and_load() {
    let mut w = dvor();
    let mut seen = Vec::new();
    let t = watch(&mut w, 0.0, 30.0, &mut seen);
    let save = w.save();
    let text = ron::to_string(&save).unwrap();
    assert!(text.contains("director"), "{text}");
    let mut after = Vec::new();
    watch(&mut w, t, 60.0, &mut after);
    let mut again = dvor();
    let save: SaveState = ron::from_str(&text).unwrap();
    again.load(&save).unwrap();
    let mut loaded = Vec::new();
    watch(&mut again, 0.0, 60.0, &mut loaded);
    // Последнее событие до сохранения помнится в журнале — оно первое в обоих.
    let rel = |v: &[(f64, String)], from: f64| -> Vec<(i64, String)> {
        v.iter()
            .filter(|(at, _)| *at > from + 1e-6)
            .map(|(at, n)| (((at - from) * 10.0).round() as i64, n.clone()))
            .collect()
    };
    let a = rel(&after, t);
    let b = rel(&loaded, 0.0);
    assert!(a.len() >= 5, "{a:?}");
    // Шаги по 1/60 в двух мирах ложатся на разные доли секунды: допуск один шаг.
    let names = |v: &[(i64, String)]| v.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>();
    assert_eq!(names(&a), names(&b));
    for ((x, _), (y, _)) in a.iter().zip(&b) {
        assert!((x - y).abs() <= 1, "{a:?}\n{b:?}");
    }
}
